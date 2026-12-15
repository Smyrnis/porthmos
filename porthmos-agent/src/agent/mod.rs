use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::{FutureExt, StreamExt, stream};
use porthmos_provider::{
    Block, ErrorKind, Message, Provider, ProviderError, Role, StopReason, TurnEvent, TurnRequest, Usage,
};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep};

use crate::retry::retry_delay;
use crate::{
    AgentConfig, AgentEvent, CancelHandle, CancelToken, FailureKind, FinishReason, GateDecision, ReleasedText,
    ResultGate, ReviewRequest, SYSTEM_PROMPT, ToolFailure, ToolHost, ToolOutcome, ToolText, cap_result,
};

const EVENT_BUFFER: usize = 64;
const REPEAT_LIMIT: u32 = 3;
const UNBOUNDED_RUN: Duration = Duration::from_secs(60 * 60 * 24 * 365);
const WITHHELD_RESULT: &str = "The owner did not release this result.";
const KEEP_WHOLE_MESSAGES: usize = 4;
const ELIDED_NOTE: &str = "[This earlier result was removed to make room. Run the tool again if it is needed.]";
const TOOL_PANICKED: &str = "the tool stopped unexpectedly";
const WITHHELD_COMMAND: &str =
    "The command was run, but its output held secrets and was withheld. Check the server before repeating it.";
const UNKNOWN_TOOL: &str = "There is no tool with that name, or this chat's mode does not allow it.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentError {
    Busy,
    EmptyModel,
}

#[derive(Debug)]
pub struct RunHandle {
    pub events: mpsc::Receiver<AgentEvent>,
    cancel: CancelOnDrop,
    held: watch::Sender<bool>,
}

#[derive(Debug)]
struct CancelOnDrop(Arc<CancelHandle>);

impl RunHandle {
    pub fn cancel(&self) {
        self.cancel.0.cancel();
    }

    pub fn hold(&self, held: bool) {
        self.held.send_replace(held);
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub struct Agent {
    shared: Arc<Shared>,
}

struct Shared {
    provider: Arc<dyn Provider>,
    tools: Arc<dyn ToolHost>,
    gate: Arc<dyn ResultGate>,
    config: AgentConfig,
    conversation: Mutex<Vec<Message>>,
    unfinished: Mutex<Option<Unfinished>>,
    running: AtomicBool,
}

struct Unfinished {
    assistant: Message,
    results: Vec<Block>,
}

struct RunningGuard(Arc<Shared>);

struct Channel {
    events: mpsc::Sender<AgentEvent>,
    cancel: Arc<CancelHandle>,
    token: CancelToken,
}

struct Turn {
    content: Vec<Block>,
    stop: StopReason,
    usage: Option<Usage>,
}

struct ToolRun {
    result: Block,
    outcome: ToolOutcome,
}

#[derive(Default)]
struct Repeats {
    last: Option<(String, serde_json::Value)>,
    count: u32,
}

impl Agent {
    pub fn new(
        provider: Arc<dyn Provider>, tools: Arc<dyn ToolHost>, gate: Arc<dyn ResultGate>, config: AgentConfig,
    ) -> Agent {
        let shared = Shared {
            provider,
            tools,
            gate,
            config,
            conversation: Mutex::default(),
            unfinished: Mutex::default(),
            running: AtomicBool::new(false),
        };
        Agent { shared: Arc::new(shared) }
    }

    pub fn with_messages(self, messages: Vec<Message>) -> Result<Agent, AgentError> {
        let mut conversation = self.shared.conversation();
        if self.shared.running.load(Ordering::Acquire) {
            return Err(AgentError::Busy);
        }
        *conversation = messages;
        drop(conversation);
        Ok(self)
    }

    pub fn send(&self, text: String) -> Result<RunHandle, AgentError> {
        if self.shared.config.model.is_empty() {
            return Err(AgentError::EmptyModel);
        }
        if self.shared.running.swap(true, Ordering::AcqRel) {
            return Err(AgentError::Busy);
        }
        let guard = RunningGuard(Arc::clone(&self.shared));
        self.shared.commit([Message::user_text(&text)]);
        let (sender, events) = mpsc::channel(EVENT_BUFFER);
        let (cancel, token) = CancelHandle::new();
        let cancel = Arc::new(cancel);
        let channel = Channel { events: sender, cancel: Arc::clone(&cancel), token };
        let budget = self.shared.config.run_timeout.min(UNBOUNDED_RUN);
        let (held, holding) = watch::channel(false);
        tokio::spawn(async move {
            let ending = guard.0.supervise(&channel, budget, holding).await;
            drop(guard);
            let _ = channel.events.send(ending).await;
        });
        Ok(RunHandle { events, cancel: CancelOnDrop(cancel), held })
    }

    pub fn reset(&self) -> Result<(), AgentError> {
        let mut conversation = self.shared.conversation();
        if self.shared.running.load(Ordering::Acquire) {
            return Err(AgentError::Busy);
        }
        conversation.clear();
        Ok(())
    }

    pub fn messages(&self) -> Vec<Message> {
        self.shared.messages_snapshot()
    }
}

async fn spend(mut left: Duration, mut holding: watch::Receiver<bool>) {
    loop {
        let held = *holding.borrow_and_update();
        let since = Instant::now();
        let changed = tokio::select! {
            biased;
            changed = holding.changed() => changed,
            () = sleep(left), if !held => return,
        };
        if !held {
            left = left.saturating_sub(since.elapsed());
        }
        if changed.is_err() {
            return sleep(left).await;
        }
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.running.store(false, Ordering::Release);
    }
}

impl Channel {
    async fn emit(&self, event: AgentEvent) {
        if self.events.send(event).await.is_err() {
            self.cancel.cancel();
        }
    }
}

impl Repeats {
    fn record(&mut self, name: &str, arguments: &serde_json::Value, outcome: &ToolOutcome) -> bool {
        match outcome {
            ToolOutcome::Failed(FailureKind::Cancelled) => {}
            ToolOutcome::Failed(_) => {
                let same = self
                    .last
                    .as_ref()
                    .is_some_and(|(last_name, last_arguments)| last_name == name && last_arguments == arguments);
                if same {
                    self.count += 1;
                } else {
                    self.last = Some((name.into(), arguments.clone()));
                    self.count = 1;
                }
            }
            ToolOutcome::Released { .. } | ToolOutcome::Withheld => *self = Repeats::default(),
        }
        self.count >= REPEAT_LIMIT
    }
}

impl Shared {
    fn conversation(&self) -> MutexGuard<'_, Vec<Message>> {
        self.conversation.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn commit(&self, messages: impl IntoIterator<Item = Message>) {
        self.conversation().extend(messages);
    }

    // Makes room by replacing the text of the oldest tool results with a short note, keeping what the model
    // said and asked for and the newest messages whole. Returns how many results were shortened.
    fn compact(&self) -> usize {
        let mut conversation = self.conversation();
        let keep_from = conversation.len().saturating_sub(KEEP_WHOLE_MESSAGES);
        let mut removed = 0;
        for message in &mut conversation[..keep_from] {
            for block in &mut message.content {
                if let Block::ToolResult { text, .. } = block
                    && text.len() > ELIDED_NOTE.len() * 2
                {
                    *text = ELIDED_NOTE.to_string();
                    removed += 1;
                }
            }
        }
        removed
    }

    fn unfinished(&self) -> MutexGuard<'_, Option<Unfinished>> {
        self.unfinished.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn begin_tools(&self, assistant: &Message) {
        let cancelled = |block: &Block| match block {
            Block::ToolUse { id, .. } => Some(result_block(id, failed(FailureKind::Cancelled))),
            _ => None,
        };
        let results = assistant.content.iter().filter_map(cancelled).collect();
        *self.unfinished() = Some(Unfinished { assistant: assistant.clone(), results });
    }

    fn note_result(&self, result: &Block) {
        let Block::ToolResult { id, .. } = result else {
            return;
        };
        if let Some(unfinished) = self.unfinished().as_mut() {
            let same = |block: &&mut Block| matches!(block, Block::ToolResult { id: noted, .. } if noted == id);
            if let Some(slot) = unfinished.results.iter_mut().find(same) {
                *slot = result.clone();
            }
        }
    }

    fn keep_stopped_calls(&self) {
        let Some(Unfinished { assistant, results }) = self.unfinished().take() else {
            return;
        };
        self.commit([assistant, Message { role: Role::User, content: results }]);
    }

    fn request(&self) -> TurnRequest {
        TurnRequest {
            model: self.config.model.clone(),
            system: if self.config.context.is_empty() {
                SYSTEM_PROMPT.into()
            } else {
                format!("{SYSTEM_PROMPT}\n\n{}", self.config.context)
            },
            messages: self.messages_snapshot(),
            tools: self.tools.tools(),
            max_output_tokens: self.config.max_output_tokens,
        }
    }

    fn messages_snapshot(&self) -> Vec<Message> {
        self.conversation().clone()
    }

    async fn supervise(&self, channel: &Channel, budget: Duration, holding: watch::Receiver<bool>) -> AgentEvent {
        let mut cancelled = channel.token.clone();
        let ending = tokio::select! {
            biased;
            () = cancelled.cancelled() => AgentEvent::Finished(FinishReason::Cancelled),
            () = async {
                spend(budget, holding).await;
                channel.cancel.cancel();
            } => AgentEvent::Finished(FinishReason::TimedOut),
            ending = AssertUnwindSafe(self.run(channel)).catch_unwind() => ending.unwrap_or_else(|_| {
                AgentEvent::Failed(ProviderError::new(ErrorKind::Protocol, None, "the run stopped unexpectedly"))
            }),
        };
        channel.cancel.cancel();
        self.keep_stopped_calls();
        ending
    }

    async fn run(&self, channel: &Channel) -> AgentEvent {
        let mut run_output = 0u64;
        let mut repeats = Repeats::default();
        for _ in 0..self.config.max_turns {
            if channel.token.is_cancelled() {
                return AgentEvent::Finished(FinishReason::Cancelled);
            }
            let turn = loop {
                match self.turn_with_retries(channel).await {
                    Ok(turn) => break turn,
                    Err(error) if error.kind == ErrorKind::ContextTooLong => {
                        let removed = self.compact();
                        if removed == 0 {
                            return AgentEvent::Finished(FinishReason::ContextFull);
                        }
                        channel.emit(AgentEvent::Compacted { removed }).await;
                    }
                    Err(error) => return AgentEvent::Failed(error),
                }
            };
            if let Some(turn_usage) = turn.usage {
                run_output = run_output.saturating_add(turn_usage.output_tokens);
                let event = AgentEvent::Usage {
                    turn: turn_usage,
                    run_input_last: turn_usage.input_tokens,
                    run_output,
                    limit: self.config.context_limit,
                };
                channel.emit(event).await;
            }
            if channel.token.is_cancelled() {
                return AgentEvent::Finished(FinishReason::Cancelled);
            }
            let assistant = Message { role: Role::Assistant, content: turn.content };
            if !assistant.content.iter().any(|block| matches!(block, Block::ToolUse { .. })) {
                if !assistant.content.is_empty() {
                    self.commit([assistant]);
                }
                let reason = if turn.stop == StopReason::MaxTokens {
                    FinishReason::AnswerCutOff
                } else {
                    FinishReason::Answered
                };
                return AgentEvent::Finished(reason);
            }
            if let Some(turn_usage) = turn.usage.filter(|usage| usage.input_tokens >= self.config.context_limit / 4 * 3)
            {
                let removed = self.compact();
                if removed > 0 {
                    channel.emit(AgentEvent::Compacted { removed }).await;
                } else if turn_usage.input_tokens >= self.config.context_limit {
                    return AgentEvent::Finished(FinishReason::ContextFull);
                }
            }
            if run_output >= self.config.output_budget {
                return AgentEvent::Finished(FinishReason::OutputBudget);
            }
            self.begin_tools(&assistant);
            let runs = self.execute(&assistant.content, channel).await;
            *self.unfinished() = None;
            let tools_unavailable =
                runs.iter().any(|run| run.outcome == ToolOutcome::Failed(FailureKind::AuditUnavailable));
            let mut repeated = false;
            for (block, run) in
                assistant.content.iter().filter(|block| matches!(block, Block::ToolUse { .. })).zip(&runs)
            {
                if let Block::ToolUse { name, arguments, .. } = block {
                    repeated |= repeats.record(name, arguments, &run.outcome);
                }
            }
            let results = Message { role: Role::User, content: runs.into_iter().map(|run| run.result).collect() };
            self.commit([assistant, results]);
            if tools_unavailable {
                return AgentEvent::Finished(FinishReason::ToolsUnavailable);
            }
            if repeated {
                return AgentEvent::Finished(FinishReason::RepeatedFailure);
            }
        }
        AgentEvent::Finished(FinishReason::TurnLimit)
    }

    async fn turn_with_retries(&self, channel: &Channel) -> Result<Turn, ProviderError> {
        let mut attempt = 0;
        loop {
            let mut forwarded = false;
            let error = match self.stream_turn(channel, &mut forwarded).await {
                Ok(turn) => return Ok(turn),
                Err(error) => error,
            };
            match retry_delay(&error, attempt).filter(|_| !forwarded) {
                Some(delay) => sleep(delay).await,
                None => return Err(error),
            }
            attempt += 1;
        }
    }

    async fn stream_turn(&self, channel: &Channel, forwarded: &mut bool) -> Result<Turn, ProviderError> {
        let mut stream = self.provider.turn(self.request()).await?;
        let mut content = Vec::new();
        let mut usage = None;
        while let Some(event) = stream.next().await {
            match event? {
                TurnEvent::TextDelta(text) => {
                    match content.last_mut() {
                        Some(Block::Text(existing)) => existing.push_str(&text),
                        _ => content.push(Block::Text(text.clone())),
                    }
                    *forwarded = true;
                    channel.emit(AgentEvent::TextDelta(text)).await;
                }
                TurnEvent::ToolCall { id, name, arguments } => content.push(Block::ToolUse { id, name, arguments }),
                TurnEvent::Opaque(json) => content.push(Block::Opaque { provider: self.provider.kind(), json }),
                TurnEvent::Usage(turn_usage) => usage = Some(turn_usage),
                TurnEvent::Model(model) => channel.emit(AgentEvent::Model(model)).await,
                TurnEvent::Done(stop) => return Ok(Turn { content, stop, usage }),
            }
        }
        Err(ProviderError::new(ErrorKind::Protocol, None, "the turn ended without a stop reason"))
    }

    async fn execute(&self, content: &[Block], channel: &Channel) -> Vec<ToolRun> {
        let known: Vec<String> = self.tools.tools().into_iter().map(|tool| tool.name).collect();
        let calls: Vec<_> = content
            .iter()
            .filter_map(|block| match block {
                Block::ToolUse { id, name, arguments } => Some((id, name, arguments)),
                _ => None,
            })
            .collect();
        let alone = |(_, name, _): &(&String, &String, &serde_json::Value)| self.tools.exclusive(name);
        let mut runs = Vec::with_capacity(calls.len());
        let mut unknown = false;
        for group in calls.chunk_by(|one, next| !alone(one) && !alone(next)) {
            let skipped = unknown && group.first().is_some_and(alone);
            let pending: Vec<_> = group
                .iter()
                .map(|(id, name, arguments)| {
                    let known = known.contains(name);
                    self.execute_call(id, name, arguments, known, skipped, channel)
                })
                .collect();
            let done: Vec<ToolRun> = stream::iter(pending).buffered(self.config.parallel_tools.max(1)).collect().await;
            unknown |= done.iter().any(|run| run.outcome == ToolOutcome::Failed(FailureKind::OutcomeUnknown));
            runs.extend(done);
        }
        runs
    }

    async fn execute_call(
        &self, id: &str, name: &str, arguments: &serde_json::Value, known: bool, skipped: bool, channel: &Channel,
    ) -> ToolRun {
        channel.emit(AgentEvent::ToolStarted { id: id.into(), name: name.into(), arguments: arguments.clone() }).await;
        let mut status = None;
        let mut approval = None;
        let mut reason = None;
        let (text, is_error, outcome) = if !known {
            (error_text(UNKNOWN_TOOL), true, ToolOutcome::Failed(FailureKind::Denied))
        } else if skipped {
            failed(FailureKind::NotRun)
        } else {
            if self.tools.exclusive(name) {
                self.note_result(&result_block(id, failed(FailureKind::OutcomeUnknown)));
            }
            let call =
                AssertUnwindSafe(self.tools.call(name, arguments.clone(), channel.token.clone())).catch_unwind().await;
            let panicked = || {
                let kind = if self.tools.exclusive(name) { FailureKind::OutcomeUnknown } else { FailureKind::Failed };
                Err(ToolFailure { kind, message: TOOL_PANICKED.into(), approval: None })
            };
            match call.unwrap_or_else(|_| panicked()) {
                Ok(output) => {
                    (status, approval) = (output.status, output.approval);
                    self.review(id, name, output, channel).await
                }
                Err(failure) => {
                    approval = failure.approval;
                    if matches!(failure.kind, FailureKind::Failed | FailureKind::Declined) {
                        reason = reason_text(&failure.message);
                    }
                    let (text, is_error, outcome) = match &reason {
                        Some(reason) if failure.kind == FailureKind::Declined => (
                            error_text(&format!(
                                "The owner declined this call and said: {} Do not retry it; follow what they said.",
                                ended(reason)
                            )),
                            true,
                            ToolOutcome::Failed(failure.kind),
                        ),
                        Some(reason) => {
                            (error_text(&format!("The tool failed: {reason}")), true, ToolOutcome::Failed(failure.kind))
                        }
                        None => failed(failure.kind),
                    };
                    if failure.kind == FailureKind::Withheld && self.tools.exclusive(name) {
                        (error_text(WITHHELD_COMMAND), is_error, outcome)
                    } else {
                        (text, is_error, outcome)
                    }
                }
            }
        };
        let result = result_block(id, (text, is_error, outcome.clone()));
        self.note_result(&result);
        channel
            .emit(AgentEvent::ToolFinished { id: id.into(), outcome: outcome.clone(), status, approval, reason })
            .await;
        ToolRun { result, outcome }
    }

    async fn review(&self, id: &str, name: &str, output: ToolText, channel: &Channel) -> (String, bool, ToolOutcome) {
        let (text, truncated) = cap_result(&output.text, output.truncated, self.config.tool_result_bytes);
        channel.emit(AgentEvent::ToolResultHeld { id: id.into() }).await;
        let request = ReviewRequest { tool: name, text: &text, truncated };
        let decision = AssertUnwindSafe(self.gate.review(request, channel.token.clone()))
            .catch_unwind()
            .await
            .unwrap_or(GateDecision::Withhold);
        match decision {
            GateDecision::Release => {
                let released = ReleasedText::new(&text);
                (text, false, ToolOutcome::Released { text: released, truncated })
            }
            GateDecision::Withhold => (error_text(WITHHELD_RESULT), true, ToolOutcome::Withheld),
        }
    }
}

const MAX_REASON_CHARS: usize = 400;

// The reason a tool gave for failing, on one line and short enough to be cheap in the model's context.
fn reason_text(message: &str) -> Option<String> {
    let line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let line: String = line.chars().filter(|character| !character.is_control()).take(MAX_REASON_CHARS).collect();
    (!line.is_empty()).then_some(line)
}

fn error_text(sentence: &str) -> String {
    format!("error: {sentence}")
}

fn ended(reason: &str) -> String {
    let reason = reason.trim_end();
    if reason.ends_with(['.', '!', '?']) { reason.to_string() } else { format!("{reason}.") }
}

fn failed(kind: FailureKind) -> (String, bool, ToolOutcome) {
    (error_text(failure_sentence(kind)), true, ToolOutcome::Failed(kind))
}

fn result_block(id: &str, (text, is_error, _): (String, bool, ToolOutcome)) -> Block {
    Block::ToolResult { id: id.into(), text, is_error }
}

fn failure_sentence(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::Denied => "The policy denied this call.",
        FailureKind::Declined => {
            "The owner declined this call. Do not retry it; say what you would do instead and let them choose."
        }
        FailureKind::Withheld => "The result was withheld because it held secrets.",
        FailureKind::Failed => "The tool failed.",
        FailureKind::Busy => "The connection is busy; try again later.",
        FailureKind::TimedOut => "The tool timed out.",
        FailureKind::Cancelled => "The call was cancelled.",
        FailureKind::AuditUnavailable => "The audit log is unavailable, so nothing more can run.",
        FailureKind::OutcomeUnknown => {
            "The command may or may not have run, or may still be running. Check the server before doing anything else."
        }
        FailureKind::NotRun => "Not run, because the outcome of an earlier command is unknown.",
    }
}

#[cfg(test)]
mod tests;

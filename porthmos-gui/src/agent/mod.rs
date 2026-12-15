use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use porthmos_core::conversations::SavedStep;
use porthmos_core::{
    AgentEvent, AgentId, AgentMode, Approval, ApprovalAsk, ApprovalCard, CardAnswer, CardId, FailureKind, FinishReason,
    ReleasedText, SessionId, ToolOutcome, change_preview, i18n,
};

use crate::view::agent::card::preview;

pub const ARM_DELAY: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub struct Conversations {
    by_name: HashMap<String, Conversation>,
    modes: HashMap<String, (SessionId, AgentMode)>,
    last_agent: AgentId,
    opening: HashMap<AgentId, (String, SessionId)>,
}

#[derive(Debug)]
pub struct Conversation {
    pub entries: Vec<Entry>,
    pub running: bool,
    pub usage: Option<(u64, u64)>,
    pub limit: u64,
    pub model: Option<String>,
    pub card: Option<Card>,
    answered: Option<CardId>,
    agent: AgentId,
    session: SessionId,
    stale: bool,
    unsent_command: bool,
    open_steps: HashSet<String>,
}

#[derive(Debug)]
pub struct Card {
    pub approval: ApprovalCard,
    pub waiting: usize,
    pub opened: bool,
    pub shown_at: Instant,
    pub alternate: bool,
}

impl Card {
    fn armed(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.shown_at) >= ARM_DELAY
    }

    pub fn can_remember(&self) -> bool {
        matches!(self.approval.ask, ApprovalAsk::Run { rememberable: true, .. })
    }

    pub fn can_allow(&self) -> bool {
        match &self.approval.ask {
            ApprovalAsk::Run { .. } => true,
            ApprovalAsk::Send { text, .. } => self.opened || preview(text.as_str()).1,
        }
    }
}

#[derive(Debug)]
pub enum Entry {
    User(String),
    Answer(String),
    Tool(ToolRow),
    Notice(Notice),
    Divider,
}

pub struct ToolRow {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub command: Option<String>,
    pub status: ToolStatus,
    pub exit: Option<u32>,
    pub approval: Option<Approval>,
    pub output: Option<ReleasedText>,
    pub reason: Option<String>,
    pub expanded: bool,
}

impl std::fmt::Debug for ToolRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolRow")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("exit", &self.exit)
            .field("approval", &self.approval)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Waiting,
    Done { truncated: bool },
    Withheld,
    Failed(FailureKind),
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub is_error: bool,
    pub open_settings: bool,
    pub can_continue: bool,
}

fn restored(step: SavedStep) -> Entry {
    match step {
        SavedStep::User(text) => Entry::User(text),
        SavedStep::Answer(text) => Entry::Answer(text),
        SavedStep::Tool { id, name, arguments, output, failed } => {
            let status = match &output {
                Some(text) if failed => ToolStatus::Failed(failure_in(text.as_str())),
                _ if failed => ToolStatus::Failed(FailureKind::Failed),
                Some(_) => ToolStatus::Done { truncated: false },
                None => ToolStatus::Stopped,
            };
            let exit = output
                .as_ref()
                .filter(|_| !failed)
                .and_then(|text| text.as_str().strip_prefix("exit status: "))
                .and_then(|rest| rest.lines().next()?.trim().parse().ok());
            Entry::Tool(ToolRow {
                command: change_preview(&name, &arguments),
                arguments: arguments.to_string(),
                id,
                name,
                status,
                exit,
                approval: None,
                reason: None,
                output: output.filter(|_| !failed),
                expanded: false,
            })
        }
    }
}

// A saved chat keeps only the sentence the model was told, so the kind is read back from it.
fn failure_in(text: &str) -> FailureKind {
    [
        ("The owner declined", FailureKind::Declined),
        ("The policy denied", FailureKind::Denied),
        ("The tool timed out", FailureKind::TimedOut),
        ("The call was cancelled", FailureKind::Cancelled),
    ]
    .into_iter()
    .find_map(|(sentence, kind)| text.contains(sentence).then_some(kind))
    .unwrap_or(FailureKind::Failed)
}

fn asks_to_run(approval: &ApprovalCard) -> bool {
    porthmos_core::changes_server(&approval.tool) && matches!(approval.ask, ApprovalAsk::Run { .. })
}

fn finish_key(reason: FinishReason) -> Option<&'static str> {
    Some(match reason {
        FinishReason::Answered => return None,
        FinishReason::AnswerCutOff => "agent.finish.answer_cut_off",
        FinishReason::Cancelled => "agent.finish.cancelled",
        FinishReason::TurnLimit => "agent.finish.turn_limit",
        FinishReason::OutputBudget => "agent.finish.output_budget",
        FinishReason::ContextFull => "agent.finish.context_full",
        FinishReason::TimedOut => "agent.finish.timed_out",
        FinishReason::ToolsUnavailable => "agent.finish.tools_unavailable",
        FinishReason::RepeatedFailure => "agent.finish.repeated_failure",
    })
}

impl Conversation {
    pub fn steps_toggled(&self, first: &str) -> bool {
        self.open_steps.contains(first)
    }

    pub fn running_agent(&self) -> Option<AgentId> {
        self.running.then_some(self.agent)
    }

    fn notice(&mut self, text: String, is_error: bool, open_settings: bool) {
        self.entries.push(Entry::Notice(Notice { text, is_error, open_settings, can_continue: false }));
    }

    // Offers a button to carry on after a run that ended before the answer was whole.
    fn continuable(&mut self) {
        if let Some(Entry::Notice(notice)) = self.entries.last_mut() {
            notice.can_continue = true;
        }
    }

    fn row(&mut self, id: &str) -> Option<&mut ToolRow> {
        self.entries.iter_mut().rev().find_map(|entry| match entry {
            Entry::Tool(row) if row.id == id => Some(row),
            _ => None,
        })
    }

    fn show(&mut self, approval: ApprovalCard, waiting: usize) {
        match &mut self.card {
            Some(card) if card.approval.id == approval.id => card.waiting = waiting,
            _ if self.answered == Some(approval.id) => {}
            _ => {
                self.unsent_command |= asks_to_run(&approval);
                let alternate = self.card.as_ref().is_some_and(|card| !card.alternate);
                self.card = Some(Card { approval, waiting, opened: false, shown_at: Instant::now(), alternate });
            }
        }
    }

    fn stop(&mut self) {
        self.running = false;
        self.card = None;
        let unsent = self.unsent_command;
        for entry in &mut self.entries {
            if let Entry::Tool(row) = entry
                && matches!(row.status, ToolStatus::Running | ToolStatus::Waiting)
            {
                row.status = if row.command.is_some() && !unsent {
                    ToolStatus::Failed(FailureKind::OutcomeUnknown)
                } else {
                    ToolStatus::Stopped
                };
            }
        }
    }

    fn apply(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TextDelta(delta) => match self.entries.last_mut() {
                Some(Entry::Answer(answer)) => answer.push_str(&delta),
                _ => self.entries.push(Entry::Answer(delta)),
            },
            AgentEvent::ToolStarted { id, name, arguments } => {
                let command = change_preview(&name, &arguments);
                self.entries.push(Entry::Tool(ToolRow {
                    id,
                    name,
                    arguments: arguments.to_string(),
                    command,
                    status: ToolStatus::Running,
                    exit: None,
                    approval: None,
                    output: None,
                    reason: None,
                    expanded: false,
                }));
            }
            AgentEvent::ToolResultHeld { id } => {
                if let Some(row) = self.row(&id) {
                    row.status = ToolStatus::Waiting;
                }
            }
            AgentEvent::ToolFinished { id, outcome, status, approval, reason } => {
                let next_waits = self.card.as_ref().is_some_and(|card| asks_to_run(&card.approval));
                if !next_waits && self.row(&id).is_some_and(|row| row.command.is_some()) {
                    self.unsent_command = false;
                }
                if let Some(row) = self.row(&id) {
                    (row.exit, row.approval, row.reason) = (status, approval, reason);
                    match outcome {
                        ToolOutcome::Released { text, truncated } => {
                            row.status = ToolStatus::Done { truncated };
                            row.output = Some(text);
                        }
                        ToolOutcome::Withheld => row.status = ToolStatus::Withheld,
                        ToolOutcome::Failed(kind) => row.status = ToolStatus::Failed(kind),
                    }
                }
            }
            AgentEvent::Compacted { removed } => {
                self.notice(i18n::plural("gui.agent.compacted", removed), false, false);
            }
            AgentEvent::Usage { run_input_last, run_output, limit, .. } => {
                self.usage = Some((run_input_last, run_output));
                self.limit = limit;
            }
            AgentEvent::Finished(reason) => {
                self.stop();
                if let Some(key) = finish_key(reason) {
                    self.notice(i18n::text(key), false, false);
                    if matches!(
                        reason,
                        FinishReason::AnswerCutOff
                            | FinishReason::TurnLimit
                            | FinishReason::OutputBudget
                            | FinishReason::TimedOut
                    ) {
                        self.continuable();
                    }
                }
            }
            AgentEvent::Model(model) => self.model = Some(model),
            AgentEvent::Failed(_) => self.stop(),
        }
    }
}

impl Conversations {
    pub fn send(&mut self, name: &str, session: SessionId, text: &str) -> Option<AgentId> {
        let text = text.trim();
        if text.is_empty() || self.by_name.get(name).is_some_and(|conversation| conversation.running) {
            return None;
        }
        let fresh = self.last_agent + 1;
        if let Some(conversation) = self.by_name.get_mut(name) {
            for entry in &mut conversation.entries {
                if let Entry::Notice(notice) = entry {
                    notice.can_continue = false;
                }
            }
        }
        let conversation = self.by_name.entry(name.to_string()).or_insert_with(|| Conversation {
            entries: Vec::new(),
            running: false,
            usage: None,
            limit: 0,
            card: None,
            answered: None,
            agent: fresh,
            session,
            stale: false,
            unsent_command: false,
            model: None,
            open_steps: HashSet::new(),
        });
        let reconnected = conversation.session != session;
        if (reconnected || conversation.stale) && !conversation.entries.is_empty() {
            conversation.entries.push(Entry::Divider);
        }
        if reconnected {
            conversation.agent = fresh;
            conversation.session = session;
        }
        self.last_agent = self.last_agent.max(conversation.agent);
        conversation.stale = false;
        conversation.running = true;
        conversation.usage = None;
        conversation.unsent_command = false;
        conversation.entries.push(Entry::User(text.to_string()));
        Some(conversation.agent)
    }

    fn running(&mut self, agent: AgentId) -> Option<(&String, &mut Conversation)> {
        self.by_name.iter_mut().find(|(_, conversation)| conversation.agent == agent && conversation.running)
    }

    pub fn apply(&mut self, agent: AgentId, event: AgentEvent) {
        if let Some((_, conversation)) = self.running(agent) {
            conversation.apply(event);
        }
    }

    pub fn refused(&mut self, agent: AgentId, message: String, needs_settings: bool) -> Option<(String, String)> {
        let (name, conversation) = self.running(agent)?;
        let sent = conversation.entries.iter().rposition(|entry| matches!(entry, Entry::User(_)))?;
        let Entry::User(text) = conversation.entries.remove(sent) else {
            return None;
        };
        conversation.stop();
        conversation.notice(message, true, needs_settings);
        Some((name.clone(), text))
    }

    pub fn failed(&mut self, agent: AgentId, message: String) {
        if let Some((_, conversation)) = self.running(agent) {
            conversation.stop();
            conversation.notice(message, true, false);
            conversation.continuable();
        }
    }

    pub fn redacted(&mut self, agent: AgentId, count: usize) {
        if let Some((_, conversation)) = self.running(agent) {
            conversation.notice(i18n::plural("agent.input_redacted", count), false, false);
        }
    }

    pub fn approval(&mut self, agent: AgentId, approval: Option<ApprovalCard>, waiting: usize) {
        match approval {
            Some(approval) => {
                if let Some((_, conversation)) = self.running(agent) {
                    conversation.show(approval, waiting);
                }
            }
            None => {
                for conversation in self.by_name.values_mut().filter(|conversation| conversation.agent == agent) {
                    conversation.card = None;
                }
            }
        }
    }

    pub fn expired(&mut self, agent: AgentId) {
        if let Some((_, conversation)) = self.running(agent) {
            conversation.notice(i18n::text("gui.agent.expired"), false, false);
        }
    }

    pub fn card_mut(&mut self, name: &str) -> Option<&mut Card> {
        self.by_name.get_mut(name)?.card.as_mut()
    }

    pub fn mode(&self, name: &str, session: SessionId) -> AgentMode {
        let chosen = self.modes.get(name).filter(|(chosen_in, _)| *chosen_in == session);
        chosen.map_or_else(AgentMode::default, |(_, mode)| *mode)
    }

    pub fn set_mode(&mut self, name: &str, session: SessionId, mode: AgentMode) {
        self.modes.insert(name.to_string(), (session, mode));
    }

    pub fn answer(&mut self, name: &str, answer: CardAnswer, now: Instant) -> Option<(AgentId, CardId)> {
        let conversation = self.by_name.get_mut(name)?;
        let card = conversation.card.as_ref()?;
        let allowed = match answer {
            CardAnswer::Decline => true,
            CardAnswer::Allow => card.can_allow(),
            CardAnswer::Remember => card.can_remember(),
        };
        if !card.armed(now) || !allowed {
            return None;
        }
        if answer != CardAnswer::Decline {
            conversation.unsent_command = false;
        }
        conversation.answered = Some(card.approval.id);
        conversation.card.take().map(|card| (conversation.agent, card.approval.id))
    }

    pub fn open(&mut self, name: &str, now: Instant) {
        if let Some(card) = self.card_mut(name).filter(|card| card.armed(now)) {
            card.opened = true;
        }
    }

    pub fn waiting(&self) -> (usize, Vec<String>) {
        let waiting = |conversation: &Conversation| conversation.card.as_ref().map(|card| card.waiting);
        let mut names: Vec<String> = self
            .by_name
            .iter()
            .filter(|(_, conversation)| conversation.card.is_some())
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        (self.by_name.values().filter_map(waiting).sum(), names)
    }

    pub fn pending_for(&self, session: SessionId) -> usize {
        self.by_name
            .values()
            .filter(|conversation| conversation.session == session && conversation.card.is_some())
            .count()
    }

    pub fn disconnected(&mut self, session: SessionId) {
        self.modes.retain(|_, (chosen_in, _)| *chosen_in != session);
        for conversation in self.by_name.values_mut().filter(|conversation| conversation.session == session) {
            conversation.stop();
        }
    }

    pub fn provider_changed(&mut self) {
        self.modes.clear();
        for conversation in self.by_name.values_mut() {
            conversation.stale = true;
            conversation.entries.retain(|entry| !matches!(entry, Entry::Notice(notice) if notice.open_settings));
        }
    }

    /// This chat moved to another provider: its mode is forgotten and what came before is marked as left behind.
    pub fn provider_changed_for(&mut self, name: &str) {
        self.modes.remove(name);
        if let Some(conversation) = self.by_name.get_mut(name) {
            conversation.stale = true;
            conversation.entries.retain(|entry| !matches!(entry, Entry::Notice(notice) if notice.open_settings));
        }
    }

    pub fn reset(&mut self, name: &str) -> Option<AgentId> {
        if self.by_name.get(name)?.running {
            return None;
        }
        self.modes.remove(name);
        self.by_name.remove(name).map(|conversation| conversation.agent)
    }

    pub fn open_saved(&mut self, name: &str, session: SessionId) -> Option<AgentId> {
        if self.by_name.get(name).is_some_and(|conversation| conversation.running) {
            return None;
        }
        self.last_agent += 1;
        self.opening.insert(self.last_agent, (name.to_string(), session));
        Some(self.last_agent)
    }

    pub fn opened(&mut self, agent: AgentId, steps: Vec<SavedStep>) -> Option<AgentId> {
        let (name, session) = self.opening.remove(&agent)?;
        if self.by_name.get(&name).is_some_and(|conversation| conversation.running) {
            return None;
        }
        let conversation = Conversation {
            entries: steps.into_iter().map(restored).collect(),
            running: false,
            usage: None,
            limit: 0,
            card: None,
            answered: None,
            agent,
            session,
            stale: false,
            unsent_command: false,
            model: None,
            open_steps: HashSet::new(),
        };
        self.by_name.insert(name, conversation).map(|replaced| replaced.agent)
    }

    pub fn deleted(&mut self, agent: AgentId) {
        self.by_name.retain(|_, conversation| conversation.agent != agent || conversation.running);
    }

    pub fn context_dropped(&mut self, agent: AgentId) {
        if let Some((_, conversation)) = self.running(agent) {
            let sent = conversation.entries.iter().rposition(|entry| matches!(entry, Entry::User(_)));
            let notice = Notice {
                text: i18n::text("gui.agent.context_dropped"),
                is_error: false,
                open_settings: false,
                can_continue: false,
            };
            conversation.entries.insert(sent.unwrap_or(conversation.entries.len()), Entry::Notice(notice));
        }
    }

    pub fn get(&self, name: &str) -> Option<&Conversation> {
        self.by_name.get(name)
    }

    pub fn toggle_steps(&mut self, name: &str, index: usize) {
        let Some(conversation) = self.by_name.get_mut(name) else {
            return;
        };
        let Some(Entry::Tool(row)) = conversation.entries.get(index) else {
            return;
        };
        let first = row.id.clone();
        if !conversation.open_steps.remove(&first) {
            conversation.open_steps.insert(first);
        }
    }

    pub fn toggle_row(&mut self, name: &str, id: &str) {
        if let Some(row) = self.by_name.get_mut(name).and_then(|conversation| conversation.row(id)) {
            row.expanded = !row.expanded;
        }
    }
}

#[cfg(test)]
mod tests;

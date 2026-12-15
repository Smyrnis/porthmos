use super::audit::OwnerTrail;
use porthmos_audit::Outcome;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use porthmos_broker::{Broker, BrokerError, Call, Mode, OWNER_ROLE, Subject, ToolResult};
use porthmos_monitor::hides_or_reorders_text;
use porthmos_redact::PathRules;
use porthmos_vfs::{CommandOutput, CommandRunner, ProtocolError, async_trait};
use serde_json::json;
use tokio::{
    sync::{Semaphore, mpsc::UnboundedSender, oneshot},
    time::Instant,
};

use super::super::{Engine, Event, Internal, RunId, SessionId, SnippetOutcome, SnippetResult};
use crate::{
    Message, Severity,
    config::snippets::{self, Snippet, SnippetsError, problem_text},
    i18n,
    tasks::Scope,
};

pub(crate) const SNIPPET_OUTPUT_CAP: usize = 256 * 1024;
pub(crate) const SNIPPET_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const SNIPPET_PARALLEL: usize = 8;

struct LiveTarget {
    session: SessionId,
    _cancel: oneshot::Sender<()>,
}

#[derive(Default)]
pub(crate) struct SnippetRun {
    live: HashMap<(RunId, String), LiveTarget>,
    commands: HashMap<RunId, String>,
    permits: HashMap<RunId, Arc<Semaphore>>,
    queue: VecDeque<String>,
    current: Option<String>,
    waiting: HashMap<String, Vec<RunId>>,
}

impl SnippetRun {
    fn is_idle(&self, run: RunId) -> bool {
        !self.live.keys().any(|(live, _)| *live == run) && !self.waiting.values().any(|runs| runs.contains(&run))
    }
}

fn shown(bytes: &[u8]) -> (String, usize) {
    let text = String::from_utf8_lossy(bytes);
    let mut kept = String::new();
    let mut consumed = 0;
    for character in text.chars() {
        if consumed + character.len_utf8() > SNIPPET_OUTPUT_CAP {
            break;
        }
        consumed += character.len_utf8();
        let plain = !character.is_control() || matches!(character, '\n' | '\t');
        if plain && !hides_or_reorders_text(character) {
            kept.push(character);
        }
    }
    (kept, text.len() - consumed)
}

struct Observed {
    inner: Arc<dyn CommandRunner>,
    failure: Mutex<Option<String>>,
}

impl Observed {
    fn failure(&self) -> Option<String> {
        self.failure.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

#[async_trait]
impl CommandRunner for Observed {
    async fn run_with_input(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let ran = self.inner.run_with_input(command, input).await;
        if let Err(error) = &ran {
            *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
        }
        ran
    }
}

fn judge(ran: Result<ToolResult, BrokerError>, observed: &Observed, elapsed: Duration) -> SnippetOutcome {
    match ran {
        Err(BrokerError::TimedOut) => SnippetOutcome::TimedOut,
        Err(
            error @ (BrokerError::Cancelled
            | BrokerError::UnknownTool
            | BrokerError::BadArguments(_)
            | BrokerError::Denied(_)
            | BrokerError::Unsupported
            | BrokerError::Declined
            | BrokerError::AuditUnavailable
            | BrokerError::AuditWriteFailed
            | BrokerError::Withheld
            | BrokerError::OutcomeUnknown
            | BrokerError::Failed(_)),
        ) => {
            let reason = observed.failure().unwrap_or_else(|| error.to_string());
            SnippetOutcome::Failed(Message::new(i18n::text_with("snippets.run_failed", &[("reason", &reason)])))
        }
        Ok(output) => {
            let (stdout, stdout_hidden) = shown(output.text.as_bytes());
            let (stderr, stderr_hidden) = shown(output.stderr.as_bytes());
            SnippetOutcome::Finished(SnippetResult {
                status: output.status,
                stdout,
                stderr,
                stdout_hidden,
                stderr_hidden,
                elapsed,
            })
        }
    }
}

struct Target {
    run: RunId,
    connection: String,
    command: String,
    runner: Arc<dyn CommandRunner>,
    broker: Arc<Broker>,
    permits: Arc<Semaphore>,
    internal: UnboundedSender<Internal>,
    trail: OwnerTrail,
}

async fn execute(target: Target, mut cancelled: oneshot::Receiver<()>) {
    let Target { run, connection, command, runner, broker, permits, internal, trail } = target;
    let notify = |outcome| {
        let _ = internal.send(Internal::SnippetRan { run, connection: connection.clone(), outcome });
    };
    let permit = tokio::select! {
        _ = &mut cancelled => return,
        permit = permits.acquire_owned() => permit,
    };
    let Ok(_permit) = permit else {
        return;
    };
    notify(SnippetOutcome::Started);
    let started = Instant::now();
    let observed = Observed { inner: runner, failure: Mutex::new(None) };
    let rules = PathRules::new(&[]);
    let (_keep_open, never) = oneshot::channel();
    let call = Call {
        subject: Subject::user("owner").with_roles([OWNER_ROLE]),
        connection: &connection,
        tier: None,
        tool: "run_command",
        arguments: json!({ "command": command }),
        runner: Some(&observed),
        rules: &rules,
        desk: None,
        timeout: Some(SNIPPET_TIMEOUT),
        output_cap: None,
        mode: Some(Mode::Allow),
        cancel: never,
    };
    let ran = tokio::select! {
        _ = &mut cancelled => return trail.record("snippet", Outcome::Cancelled, &command),
        ran = broker.run(call) => ran,
    };
    let succeeded = matches!(&ran, Ok(output) if output.status == Some(0));
    trail.record("snippet", if succeeded { Outcome::Ok } else { Outcome::Failed }, &command);
    notify(judge(ran, &observed, started.elapsed()));
}

impl Engine {
    pub(crate) fn publish_snippets(&self) {
        self.emit(Event::Snippets(self.snippets.iter().cloned().collect()));
    }

    fn refuse_protected_snippets(&self) -> bool {
        let protected = self.snippets.is_protected();
        if protected {
            self.report(Severity::Error, i18n::text("snippets.protected"));
        }
        protected
    }

    fn save_snippets(&self) {
        if let Err(err) = snippets::save_to(&self.host.paths.snippets_file(), &self.snippets) {
            self.report(Severity::Error, format!("{err:#}"));
        }
    }

    pub(crate) fn save_snippet(&mut self, original: Option<String>, snippet: Snippet) {
        let name = snippet.name.clone();
        match self.snippets.upsert(original.as_deref(), snippet) {
            Ok(()) => {}
            Err(SnippetsError::Protected) => {
                self.refuse_protected_snippets();
                return;
            }
            Err(SnippetsError::Duplicate) => {
                self.report(Severity::Error, i18n::text_with("snippets.duplicate", &[("name", &name)]));
                return;
            }
            Err(SnippetsError::Full) => {
                let max = snippets::MAX_SNIPPETS.to_string();
                self.report(Severity::Error, i18n::text_with("snippets.full", &[("max", &max)]));
                return;
            }
            Err(SnippetsError::Invalid(problem)) => {
                let values = [("name", name.as_str()), ("reason", &problem_text(problem))];
                self.report(Severity::Error, i18n::text_with("snippets.invalid", &values));
                return;
            }
        }
        self.save_snippets();
        self.publish_snippets();
    }

    pub(crate) fn delete_snippet(&mut self, name: &str) {
        if self.refuse_protected_snippets() {
            return;
        }
        if self.snippets.remove(name).is_some() {
            self.save_snippets();
            self.publish_snippets();
        }
    }

    pub(crate) fn import_snippets(&mut self, path: &Path) {
        if self.refuse_protected_snippets() {
            return;
        }
        let incoming = match snippets::read_import(path) {
            Ok(incoming) => incoming,
            Err(err) => {
                let reason = format!("{err:#}");
                self.report(Severity::Error, i18n::text_with("snippets.import_failed", &[("reason", &reason)]));
                return;
            }
        };
        let Ok(count) = self.snippets.import(incoming) else {
            return;
        };
        if count.added > 0 {
            self.save_snippets();
            self.publish_snippets();
        }
        let values = [
            ("added", count.added.to_string()),
            ("taken", count.taken.to_string()),
            ("invalid", count.invalid.to_string()),
        ];
        let values = values.each_ref().map(|(key, value)| (*key, value.as_str()));
        self.report(Severity::Info, i18n::text_with("snippets.imported", &values));
        if count.over_limit > 0 {
            let max = snippets::MAX_SNIPPETS.to_string();
            self.report(Severity::Error, i18n::text_with("snippets.full", &[("max", &max)]));
        }
    }

    pub(crate) fn export_snippets(&self, path: &Path) {
        if self.refuse_protected_snippets() {
            return;
        }
        let file = path.display().to_string();
        match snippets::export_to(path, &self.snippets) {
            Ok(count) => {
                let count = count.to_string();
                let values = [("count", count.as_str()), ("path", file.as_str())];
                self.report(Severity::Info, i18n::text_with("snippets.exported", &values));
            }
            Err(err) => {
                let reason = format!("{err:#}");
                self.report(Severity::Error, i18n::text_with("snippets.export_failed", &[("reason", &reason)]));
            }
        }
    }

    fn snippet_event(&self, run: RunId, connection: &str, outcome: SnippetOutcome) {
        self.emit(Event::SnippetRan { run, connection: connection.to_string(), outcome });
    }

    fn snippet_unsupported(&self, run: RunId, connection: &str) {
        let message = Message::new(i18n::text_with("snippets.cannot_run", &[("name", connection)]));
        self.snippet_event(run, connection, SnippetOutcome::Unsupported(message));
    }

    pub(crate) fn run_snippet(&mut self, run: RunId, command: String, connections: Vec<String>) {
        let mut seen = HashSet::new();
        let names: Vec<String> = connections.into_iter().filter(|name| seen.insert(name.clone())).collect();
        if names.is_empty() {
            return;
        }
        self.snippet_run.commands.insert(run, command.clone());
        for name in names {
            self.place_snippet_target(run, name, &command);
        }
        self.forget_snippet_run_if_idle(run);
        if self.snippet_run.current.is_none() {
            self.snippet_connect_next();
        }
    }

    fn place_snippet_target(&mut self, run: RunId, name: String, command: &str) {
        if let Some(session) = self.session_for(&name) {
            self.start_snippet_target(run, name, session, command);
            return;
        }
        let entries = match self.all_profiles() {
            Ok(entries) => entries,
            Err(err) => {
                self.snippet_event(run, &name, SnippetOutcome::ConnectFailed(Message::new(format!("{err:#}"))));
                return;
            }
        };
        let Some(entry) = entries.iter().find(|entry| entry.name == name && !entry.source.is_orphan_labels()) else {
            let message = Message::new(i18n::text_with("snippets.not_saved", &[("name", &name)]));
            self.snippet_event(run, &name, SnippetOutcome::ConnectFailed(message));
            return;
        };
        if !snippets::runs_commands(&entry.protocol) {
            self.snippet_unsupported(run, &name);
            return;
        }
        self.snippet_event(run, &name, SnippetOutcome::Connecting);
        let queued = self.snippet_run.queue.contains(&name) || self.snippet_run.current.as_deref() == Some(&name);
        self.snippet_run.waiting.entry(name.clone()).or_default().push(run);
        if !queued {
            self.snippet_run.queue.push_back(name);
        }
    }

    fn start_snippet_target(&mut self, run: RunId, name: String, session: SessionId, command: &str) {
        let Some(runner) = self.book.sessions.get(&session).and_then(|live| live.fs.runner()) else {
            self.snippet_unsupported(run, &name);
            return;
        };
        let permits =
            self.snippet_run.permits.entry(run).or_insert_with(|| Arc::new(Semaphore::new(SNIPPET_PARALLEL))).clone();
        let (cancel, cancelled) = oneshot::channel();
        self.snippet_run.live.insert((run, name.clone()), LiveTarget { session, _cancel: cancel });
        let target = Target {
            trail: self.trail(name.clone()),
            run,
            connection: name,
            command: command.to_string(),
            runner,
            broker: self.tool_run.broker(),
            permits,
            internal: self.internal.clone(),
        };
        self.tasks.spawn("snippet-run", Scope::Session(session), move |_| execute(target, cancelled));
    }

    pub(crate) fn snippet_ran(&mut self, run: RunId, connection: String, outcome: SnippetOutcome) {
        let key = (run, connection);
        if !self.snippet_run.live.contains_key(&key) {
            return;
        }
        let finished = outcome != SnippetOutcome::Started;
        if finished {
            self.snippet_run.live.remove(&key);
        }
        self.snippet_event(run, &key.1, outcome);
        if finished {
            self.forget_snippet_run_if_idle(run);
        }
    }

    fn forget_snippet_run_if_idle(&mut self, run: RunId) {
        if self.snippet_run.is_idle(run) {
            self.snippet_run.commands.remove(&run);
            self.snippet_run.permits.remove(&run);
        }
    }

    fn start_waiting_snippets(&mut self, name: &str, session: SessionId) {
        for run in self.snippet_run.waiting.remove(name).unwrap_or_default() {
            match self.snippet_run.commands.get(&run).cloned() {
                Some(command) => self.start_snippet_target(run, name.to_string(), session, &command),
                None => continue,
            }
            self.forget_snippet_run_if_idle(run);
        }
    }

    fn snippet_connect_next(&mut self) {
        while let Some(name) = self.snippet_run.queue.pop_front() {
            if !self.snippet_run.waiting.contains_key(&name) {
                continue;
            }
            self.connect(&name);
            if let Some(session) = self.session_for(&name) {
                self.start_waiting_snippets(&name, session);
            } else if self.book.connecting.contains(&name) {
                self.snippet_run.current = Some(name);
                return;
            } else {
                let message = Message::new(i18n::text_with("snippets.not_connected", &[("name", &name)]));
                self.fail_waiting_snippets(&name, &message);
            }
        }
    }

    fn fail_waiting_snippets(&mut self, name: &str, message: &Message) {
        for run in self.snippet_run.waiting.remove(name).unwrap_or_default() {
            self.snippet_event(run, name, SnippetOutcome::ConnectFailed(message.clone()));
            self.forget_snippet_run_if_idle(run);
        }
    }

    pub(crate) fn snippet_connected(&mut self, name: &str, session: SessionId) {
        if self.snippet_run.waiting.contains_key(name) {
            self.start_waiting_snippets(name, session);
        }
        if self.snippet_run.current.as_deref() == Some(name) {
            self.snippet_run.current = None;
            self.snippet_connect_next();
        }
    }

    pub(crate) fn snippet_connect_failed(&mut self, name: &str, message: &Message) {
        self.fail_waiting_snippets(name, message);
        if self.snippet_run.current.as_deref() == Some(name) {
            self.snippet_run.current = None;
            self.snippet_connect_next();
        }
    }

    pub(crate) fn cancel_snippet_run(&mut self, run: RunId, connection: Option<String>) {
        let wanted = |name: &str| connection.as_deref().is_none_or(|only| only == name);
        let mut live: Vec<String> = self
            .snippet_run
            .live
            .keys()
            .filter(|(id, name)| *id == run && wanted(name))
            .map(|(_, n)| n.clone())
            .collect();
        live.sort();
        for name in live {
            self.snippet_run.live.remove(&(run, name.clone()));
            self.snippet_event(run, &name, SnippetOutcome::Cancelled);
        }
        let mut waiting: Vec<String> = self
            .snippet_run
            .waiting
            .iter()
            .filter(|(name, runs)| runs.contains(&run) && wanted(name))
            .map(|(name, _)| name.clone())
            .collect();
        waiting.sort();
        for name in waiting {
            if let Some(runs) = self.snippet_run.waiting.get_mut(&name) {
                runs.retain(|id| *id != run);
                if runs.is_empty() {
                    self.snippet_run.waiting.remove(&name);
                }
            }
            self.snippet_event(run, &name, SnippetOutcome::Cancelled);
        }
        self.forget_snippet_run_if_idle(run);
    }

    pub(crate) fn lose_snippets_of(&mut self, session: SessionId) {
        let mut lost: Vec<(RunId, String)> = self
            .snippet_run
            .live
            .iter()
            .filter(|(_, target)| target.session == session)
            .map(|(key, _)| key.clone())
            .collect();
        lost.sort();
        for (run, name) in lost {
            self.snippet_run.live.remove(&(run, name.clone()));
            self.snippet_event(run, &name, SnippetOutcome::ConnectionLost);
            self.forget_snippet_run_if_idle(run);
        }
    }
}

#[cfg(test)]
mod tests;

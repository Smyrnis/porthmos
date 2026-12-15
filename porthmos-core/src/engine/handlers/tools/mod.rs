use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use porthmos_audit::{AuditLog, Entry};
use porthmos_broker::CommandRules;
use porthmos_broker::{
    ArgumentError, AuditSink, Broker, BrokerError, Call, Consent, ConsentAnswer, ConsentRequest, DenyReason, Mode,
    OWNER_ROLE, Policy, Registry, SinkError, Subject, Tier,
};
use porthmos_vfs::{CommandRunner, async_trait};
use serde_json::Value;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use super::super::{Engine, Event, Internal, RunId, SessionId, ToolActor, ToolArguments, ToolListing, ToolReply};
use super::agent::approval::CARD_EXPIRY;
use crate::{EnvironmentTier, Message, i18n, profiles::ConnectionEntry, tasks::Scope};

const CONSENT_TIMEOUT: Duration = CARD_EXPIRY.saturating_mul(12);
const OWNER_TIMEOUT: Duration = Duration::from_secs(60);
const OWNER_OUTPUT_CAP: usize = 256 * 1024;
const WHOLE_ARGUMENTS: &str = "arguments";

#[derive(Default)]
struct SharedAudit(Mutex<Option<AuditLog>>);

impl AuditSink for SharedAudit {
    fn append(&self, entry: Entry) -> Result<(), SinkError> {
        let log = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        AuditSink::append(&log.ok_or(SinkError)?, entry)
    }
}

struct NeverConsent;

#[async_trait]
impl Consent for NeverConsent {
    async fn ask(&self, _request: &ConsentRequest) -> ConsentAnswer {
        ConsentAnswer::Declined
    }
}

struct LiveCall {
    session: SessionId,
    generation: u64,
    cancel: Option<oneshot::Sender<()>>,
}

pub(crate) struct ToolRun {
    broker: Arc<Broker>,
    audit: Arc<SharedAudit>,
    live: HashMap<RunId, LiveCall>,
    generation: u64,
}

impl ToolRun {
    pub(crate) fn new(commands: CommandRules) -> Self {
        let audit = Arc::new(SharedAudit::default());
        let broker = Arc::new(Broker::new(
            Registry::standard(),
            Policy::default(),
            audit.clone(),
            Arc::new(NeverConsent),
            CONSENT_TIMEOUT,
        ));
        broker.set_command_rules(commands);
        Self { broker, audit, live: HashMap::new(), generation: 0 }
    }

    pub(crate) fn broker(&self) -> Arc<Broker> {
        self.broker.clone()
    }

    pub(crate) fn audit_sink(&self) -> Arc<dyn AuditSink> {
        self.audit.clone()
    }

    pub(crate) fn use_audit(&self, log: Option<AuditLog>) {
        *self.audit.0.lock().unwrap_or_else(PoisonError::into_inner) = log;
    }
}

fn subject_of(actor: ToolActor) -> Subject {
    match actor {
        ToolActor::User => Subject::user("owner"),
        ToolActor::Agent(role) => Subject::agent(role),
    }
    .with_roles([OWNER_ROLE])
}

// The owner's own calls run at the loosest mode; an agent's is set by its chat, held under its policy.
fn mode_of(actor: &ToolActor) -> Option<Mode> {
    (*actor == ToolActor::User).then_some(Mode::Allow)
}

fn tier_of(tier: EnvironmentTier) -> Tier {
    match tier {
        EnvironmentTier::Dev => Tier::Dev,
        EnvironmentTier::Staging => Tier::Staging,
        EnvironmentTier::Prod => Tier::Prod,
    }
}

fn field_of(error: &ArgumentError) -> &str {
    match error {
        ArgumentError::NotAnObject => WHOLE_ARGUMENTS,
        ArgumentError::Unknown(field) | ArgumentError::Missing(field) | ArgumentError::Invalid(field) => field,
    }
}

fn failure(error: BrokerError) -> Message {
    let text = match error {
        BrokerError::UnknownTool => i18n::text("tool.unknown"),
        BrokerError::BadArguments(problem) => i18n::text_with("tool.bad_arguments", &[("field", field_of(&problem))]),
        BrokerError::Denied(reason) => i18n::text(match reason {
            DenyReason::ToolDenied => "tool.denied.tool_denied",
            DenyReason::ToolNotAllowed => "tool.denied.tool_not_allowed",
            DenyReason::ConnectionDenied => "tool.denied.connection_denied",
            DenyReason::RiskNotPermitted => "tool.denied.risk_not_permitted",
            DenyReason::CommandDenied => "tool.denied.command_denied",
        }),
        BrokerError::Unsupported => i18n::text("tool.unsupported"),
        BrokerError::Declined => i18n::text("tool.declined"),
        BrokerError::AuditUnavailable => i18n::text("audit.unavailable"),
        BrokerError::AuditWriteFailed => i18n::text("audit.write_failed"),
        BrokerError::TimedOut | BrokerError::OutcomeUnknown => i18n::text("tool.timed_out"),
        BrokerError::Cancelled => i18n::text("tool.cancelled"),
        BrokerError::Withheld => i18n::text("tool.withheld"),
        BrokerError::Failed(reason) => i18n::text_with("tool.failed", &[("reason", &reason)]),
    };
    Message::new(text)
}

struct Delivery {
    call: RunId,
    generation: u64,
    internal: UnboundedSender<Internal>,
    sent: bool,
}

impl Delivery {
    fn send(mut self, outcome: Result<ToolReply, Message>) {
        self.sent = true;
        let _ = self.internal.send(Internal::ToolFinished { call: self.call, generation: self.generation, outcome });
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        if !self.sent {
            let outcome = Err(Message::new(i18n::text("tool.stopped")));
            let _ =
                self.internal.send(Internal::ToolFinished { call: self.call, generation: self.generation, outcome });
        }
    }
}

struct Work {
    broker: Arc<Broker>,
    call: RunId,
    generation: u64,
    subject: Subject,
    mode: Option<Mode>,
    connection: String,
    tier: Option<Tier>,
    tool: String,
    arguments: String,
    runner: Option<Arc<dyn CommandRunner>>,
    rules: porthmos_redact::PathRules,
    owner: bool,
    cancel: oneshot::Receiver<()>,
    internal: UnboundedSender<Internal>,
}

async fn execute(work: Work) {
    let Work {
        broker,
        call,
        generation,
        subject,
        mode,
        connection,
        tier,
        tool,
        arguments,
        runner,
        rules,
        owner,
        cancel,
        internal,
    } = work;
    let delivery = Delivery { call, generation, internal, sent: false };
    let arguments = serde_json::from_str(&arguments).unwrap_or(Value::Null);
    let outcome = broker
        .run(Call {
            subject,
            connection: &connection,
            tier,
            tool: &tool,
            arguments,
            runner: runner.as_deref(),
            rules: &rules,
            desk: None,
            timeout: owner.then_some(OWNER_TIMEOUT),
            output_cap: owner.then_some(OWNER_OUTPUT_CAP),
            mode,
            cancel,
        })
        .await
        .map(|result| ToolReply { text: result.text, truncated: result.truncated, redactions: result.redactions })
        .map_err(failure);
    delivery.send(outcome);
}

impl Engine {
    fn tool_failed(&self, call: RunId, message: Message) {
        self.emit(Event::ToolFinished { call, outcome: Err(message) });
    }

    pub(crate) fn connection_entry(&self, connection: &str) -> Option<ConnectionEntry> {
        self.all_profiles().ok()?.into_iter().find(|entry| entry.name == connection && !entry.source.is_orphan_labels())
    }

    pub(crate) fn local_model_only(&self, connection: &str) -> bool {
        self.connection_entry(connection).is_none_or(|entry| entry.local_model_only)
    }

    pub(crate) fn tool_tier(&self, connection: &str) -> Option<Tier> {
        let Some(entry) = self.connection_entry(connection) else {
            return Some(Tier::Prod);
        };
        let label = entry.environment.as_deref().map(str::trim).filter(|label| !label.is_empty())?;
        Some(EnvironmentTier::parse(label).map_or(Tier::Prod, tier_of))
    }

    pub(crate) fn run_tool(
        &mut self, call: RunId, actor: ToolActor, connection: String, tool: String, arguments: ToolArguments,
    ) {
        if self.tool_run.live.contains_key(&call) {
            self.tool_failed(call, Message::new(i18n::text("tool.busy")));
            return;
        }
        let Some(session) = self.session_for(&connection) else {
            let message = Message::new(i18n::text_with("tool.not_connected", &[("name", &connection)]));
            self.tool_failed(call, message);
            return;
        };
        let (cancel, cancelled) = oneshot::channel();
        self.tool_run.generation += 1;
        let generation = self.tool_run.generation;
        self.tool_run.live.insert(call, LiveCall { session, generation, cancel: Some(cancel) });
        let owner = actor == ToolActor::User;
        let work = Work {
            broker: self.tool_run.broker.clone(),
            call,
            generation,
            mode: mode_of(&actor),
            subject: subject_of(actor),
            tier: self.tool_tier(&connection),
            rules: self.path_rules_for(&connection),
            runner: self.book.sessions.get(&session).and_then(|live| live.fs.runner()),
            connection,
            tool,
            arguments: arguments.as_str().to_string(),
            owner,
            cancel: cancelled,
            internal: self.internal.clone(),
        };
        self.tasks.spawn("tool-run", Scope::Session(session), move |_| execute(work));
    }

    pub(crate) fn cancel_tool(&mut self, call: RunId) {
        if let Some(cancel) = self.tool_run.live.get_mut(&call).and_then(|live| live.cancel.take()) {
            let _ = cancel.send(());
        }
    }

    pub(crate) fn tool_finished(&mut self, call: RunId, generation: u64, outcome: Result<ToolReply, Message>) {
        if self.tool_run.live.get(&call).is_some_and(|live| live.generation == generation) {
            self.tool_run.live.remove(&call);
            self.emit(Event::ToolFinished { call, outcome });
        }
    }

    pub(crate) fn lose_tools_of(&mut self, session: SessionId) {
        let mut lost: Vec<RunId> =
            self.tool_run.live.iter().filter(|(_, live)| live.session == session).map(|(&call, _)| call).collect();
        lost.sort_unstable();
        for call in lost {
            self.cancel_tool(call);
            self.tool_run.live.remove(&call);
            self.tool_failed(call, Message::new(i18n::text("common.session_disconnected")));
        }
    }

    pub(crate) fn list_tools(&self, actor: &ToolActor) {
        let listing = self
            .tool_run
            .broker
            .describe(&subject_of(actor.clone()), mode_of(actor))
            .into_iter()
            .map(|info| ToolListing {
                name: info.name.to_string(),
                description: info.description.to_string(),
                schema: info.schema.to_string(),
            })
            .collect();
        self.emit(Event::Tools(listing));
    }
}

#[cfg(test)]
mod tests;

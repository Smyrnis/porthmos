use crate::agent_policy::{mode_ceiling, stricter};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use porthmos_agent::{Agent, AgentConfig, AgentEvent, FinishReason, RunHandle};
use porthmos_broker::{ConsentAnswer, Desk, Mode, Tier};
use porthmos_provider::{
    ChatGptAccount, ChatGptEndpoints, Endpoint, ErrorKind, Locality, ProviderError, ProviderId, ProviderKind,
    Registration, RegistrationStore, SignInError,
};
use porthmos_redact::{PathRules, redact_prose, redact_text};
use porthmos_vfs::CommandRunner;
use tokio::sync::{
    mpsc::{self, UnboundedSender},
    oneshot,
};

use super::approval::{Approver, Body, CARD_EXPIRY, Cards, Question};
use super::copilot::CopilotRun;
use super::providers::{
    KeyedProvider, LocalityOf, Prepared, ProviderMaker, account, fit_to_context, key_for, missing_key, no_address,
    prepare, read_key, real_locality, real_provider,
};
use super::{
    audited::{AuditedProvider, NOT_RECORDED},
    desk::CoreDesk,
    gate::CoreResultGate,
    host::CoreToolHost,
};
use crate::{
    Location, Message, Severity,
    config::MIN_CONTEXT_WINDOW,
    conversations::Destination,
    engine::{AgentId, CardAnswer, CardId, Engine, Event, Internal, SessionId, SignInUrl, report::Reporter},
    i18n,
    secrets::Secrets,
    tasks::Scope,
};

const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

struct KeyringSignIn {
    secrets: Secrets,
    reporter: Reporter,
}

#[async_trait::async_trait]
impl RegistrationStore for KeyringSignIn {
    async fn load(&self) -> Option<Registration> {
        let saved = read_key(&self.secrets, &account(&ProviderKind::ChatGpt.into())).await?;
        Registration::parse(&saved)
    }

    async fn save(&self, registration: &Registration) {
        let account = account(&ProviderKind::ChatGpt.into());
        match self.secrets.save(&account, &registration.to_json()).await {
            Ok(true) => self.secrets.uncache(&account),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!("saving the ChatGPT sign-in to the system keyring failed: {error}");
                self.reporter.report(Severity::Warning, i18n::text("chatgpt.not_saved"));
            }
        }
    }
}

pub(crate) struct AgentRun {
    agents: HashMap<AgentId, Bound>,
    generation: u64,
    provider_epoch: u64,
    last_card: CardId,
    pub(super) locality: LocalityOf,
    pub(super) make: ProviderMaker,
    pub(super) chatgpt: Option<Arc<ChatGptAccount>>,
    pub(in crate::engine::handlers::agent) copilot: CopilotRun,
    signing_in: Option<oneshot::Sender<()>>,
}

impl AgentRun {
    pub(crate) fn new(secrets: Secrets, reporter: Reporter, state_dir: &std::path::Path) -> Self {
        let copilot = CopilotRun::new(state_dir);
        let hub = copilot.hub.clone();
        let chatgpt = chatgpt_account(ChatGptEndpoints::default(), KeyringSignIn { secrets, reporter });
        let tokens = chatgpt.clone();
        Self {
            agents: HashMap::new(),
            generation: 0,
            provider_epoch: 0,
            last_card: 0,
            locality: Arc::new(real_locality),
            make: Arc::new(move |kind, endpoint, key| match kind {
                ProviderKind::Copilot => hub.provider(key),
                _ => real_provider(kind, endpoint, key, tokens.clone()),
            }),
            copilot,
            chatgpt,
            signing_in: None,
        }
    }
}

fn chatgpt_account(endpoints: ChatGptEndpoints, store: KeyringSignIn) -> Option<Arc<ChatGptAccount>> {
    match ChatGptAccount::new(endpoints, Arc::new(store)) {
        Ok(account) => Some(Arc::new(account)),
        Err(error) => {
            tracing::warn!("ChatGPT sign-in is not available: {error}");
            None
        }
    }
}

fn sign_in_failure(error: &SignInError) -> Message {
    Message::new(match error {
        SignInError::Denied => i18n::text("chatgpt.denied"),
        SignInError::PlanNotAllowed => i18n::text("chatgpt.plan_not_allowed"),
        SignInError::TimedOut => i18n::text("chatgpt.timed_out"),
        SignInError::Network => i18n::text("chatgpt.network"),
        SignInError::Incomplete => i18n::text("chatgpt.incomplete"),
        SignInError::Rejected(code) => i18n::text_with("chatgpt.rejected", &[("reason", code)]),
    })
}

struct Bound {
    session: SessionId,
    generation: u64,
    provider_epoch: u64,
    provider: ProviderId,
    destination: Option<Destination>,
    agent: Option<Agent>,
    history: Vec<porthmos_provider::Message>,
    phase: Phase,
    cards: Cards,
    remembered: HashSet<String>,
    // What the owner said when declining the latest card, handed to the tool host.
    decline_note: Arc<std::sync::Mutex<Option<String>>>,
    // A sudo password the owner gave with the latest approval, for that one command.
    sudo_password: super::host::sudo::Password,
    commands: HashSet<String>,
    connection: String,
    saved: Option<String>,
    restored: bool,
}

impl Bound {
    fn settle(&mut self) {
        self.phase = Phase::Idle;
        *self.sudo_password.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        if let Some(agent) = self.agent.take() {
            self.history = agent.messages();
        }
    }

    fn is_unused(&self) -> bool {
        matches!(self.phase, Phase::Idle) && self.agent.is_none() && self.history.is_empty()
    }
}

enum Phase {
    Idle,
    Starting(Box<Plan>),
    Running(RunHandle),
}

struct Plan {
    provider: ProviderId,
    endpoint: Option<Endpoint>,
    provider_epoch: u64,
    text: String,
    redactions: usize,
    connection: String,
    tier: Option<Tier>,
    mode: Mode,
    runner: Arc<dyn CommandRunner>,
    rules: PathRules,
    config: AgentConfig,
    local_only: bool,
}

struct Idle {
    agent: AgentId,
    generation: u64,
    internal: UnboundedSender<Internal>,
}

impl Drop for Idle {
    fn drop(&mut self) {
        let _ = self.internal.send(Internal::AgentIdle { agent: self.agent, generation: self.generation });
    }
}

// What the model cannot know on its own: which server this chat is about and what day it is.
fn chat_context(plan: &Plan, now: chrono::DateTime<chrono::Utc>) -> String {
    let name: String = plan.connection.chars().filter(|character| !character.is_control()).take(80).collect();
    let environment = match plan.tier {
        Some(Tier::Dev) => " It is a development server.",
        Some(Tier::Staging) => " It is a staging server.",
        Some(Tier::Prod) => " It is a production server: be careful, and prefer reading over changing.",
        None => "",
    };
    format!("This chat is about the connection \"{name}\".{environment} Today is {} (UTC).", now.format("%Y-%m-%d"))
}

const MAX_DECLINE_REASON_CHARS: usize = 300;

fn environment_of(tier: Option<Tier>) -> &'static str {
    match tier {
        Some(Tier::Dev) => "dev",
        Some(Tier::Staging) => "staging",
        Some(Tier::Prod) => "prod",
        None => "",
    }
}

fn refusal(key: &str) -> Message {
    Message::new(i18n::text(key))
}

struct Refused {
    message: Message,
    needs_settings: bool,
}

fn refused(key: &str) -> Refused {
    Refused { message: refusal(key), needs_settings: false }
}

fn naming(key: &str, values: &[(&str, &str)]) -> Message {
    Message::new(i18n::text_with(key, values))
}

fn local_needed(provider: &ProviderId) -> Refused {
    if !provider.kind().is_server() {
        return refused("agent.cloud_blocked");
    }
    let message = naming("agent.local_needed", &[("provider", &provider.to_string())]);
    Refused { message, needs_settings: true }
}

pub(super) fn failure_text(provider: ProviderKind, error: &ProviderError) -> String {
    let reason = redact_text(&error.to_string()).text;
    match error.kind {
        ErrorKind::Auth if provider == ProviderKind::ChatGpt => {
            i18n::text_with("agent.chatgpt_auth_failed", &[("reason", &reason)])
        }
        ErrorKind::Auth if provider == ProviderKind::Copilot => {
            i18n::text_with("agent.copilot_auth_failed", &[("reason", &reason)])
        }
        ErrorKind::UsageLimit if provider == ProviderKind::Copilot => i18n::text("agent.copilot_usage_limit"),
        ErrorKind::Auth => i18n::text_with("agent.auth_failed", &[("reason", &reason)]),
        ErrorKind::RateLimited { .. } => i18n::text("agent.rate_limited"),
        ErrorKind::UsageLimit => i18n::text("agent.usage_limit"),
        ErrorKind::NotEligible => i18n::text("agent.not_eligible"),
        ErrorKind::Overloaded => i18n::text("agent.overloaded"),
        ErrorKind::ContextTooLong => i18n::text("agent.context_full"),
        ErrorKind::Blocked if error.message == NOT_RECORDED => i18n::text("agent.audit_write_failed"),
        ErrorKind::Blocked => i18n::text("agent.audit_unavailable"),
        ErrorKind::InvalidRequest
        | ErrorKind::Network
        | ErrorKind::Timeout
        | ErrorKind::Protocol
        | ErrorKind::Cancelled => i18n::text_with("agent.provider_error", &[("reason", &reason)]),
    }
}

async fn forward(mut events: mpsc::Receiver<AgentEvent>, idle: Idle) {
    while let Some(event) = events.recv().await {
        let _ = idle.internal.send(Internal::AgentEvent { agent: idle.agent, generation: idle.generation, event });
    }
}

fn discard_cards(events: &UnboundedSender<Event>, agent: AgentId, bound: &mut Bound) {
    let shown = !bound.cards.is_empty();
    bound.cards.discard();
    if shown {
        let _ = events.send(Event::AgentApproval { agent, card: None, waiting: 0 });
    }
}

impl Engine {
    fn agent_refused(&self, agent: AgentId, message: Message) {
        self.emit(Event::AgentRefused { agent, message, needs_settings: false });
    }

    fn agent_needs_settings(&self, agent: AgentId, message: Message) {
        self.emit(Event::AgentRefused { agent, message, needs_settings: true });
    }

    pub(crate) fn set_agent_settings(&mut self, provider: ProviderId, model: &str) {
        if self.agent_settings.provider != provider {
            self.agent_run.provider_epoch += 1;
        }
        self.agent_settings.provider = provider;
        self.agent_settings.model = model.trim().to_string();
    }

    pub(crate) fn set_command_rules(&mut self, rules: porthmos_broker::CommandRules) {
        self.tool_run.broker().set_command_rules(rules.clone());
        self.agent_settings.commands = rules;
    }

    fn refuse_agent(&self, agent: AgentId, refused: Refused) {
        let Refused { message, needs_settings } = refused;
        self.emit(Event::AgentRefused { agent, message, needs_settings });
    }

    fn agent_cancelled(&self, agent: AgentId) {
        self.emit(Event::Agent { agent, event: AgentEvent::Finished(FinishReason::Cancelled) });
    }

    fn next_agent_generation(&mut self) -> u64 {
        self.agent_run.generation += 1;
        self.agent_run.generation
    }

    fn apply_policy(&self, connection: &str, mode: Mode) -> Mode {
        let policies = &self.agent_settings.policies;
        let entry = self.connection_entry(connection);
        let assigned = entry.as_ref().and_then(|entry| entry.policy.as_deref());
        let rules = assigned.and_then(|name| policies.get(name)).map(|policy| policy.rules.clone());
        self.tool_run.broker().set_connection_rules(connection, rules.unwrap_or_default());
        let ceiling = match entry {
            None if !policies.is_empty() => Mode::Ask,
            _ => mode_ceiling(policies, assigned),
        };
        stricter(mode, ceiling)
    }

    fn plan_agent_send(
        &self, agent: AgentId, session: SessionId, text: &str, mode: Mode, model: Option<(ProviderId, String)>,
    ) -> Result<Plan, Refused> {
        if let Some(bound) = self.agent_run.agents.get(&agent) {
            if bound.session != session {
                return Err(refused("agent.session_mismatch"));
            }
            if !matches!(bound.phase, Phase::Idle) {
                return Err(refused("agent.busy"));
            }
        }
        let live = self.book.sessions.get(&session).ok_or_else(|| refused("agent.not_connected"))?;
        let runner = live.fs.runner().ok_or_else(|| refused("agent.no_runner"))?;
        let connection = live.name.clone();
        let local_only = self.local_model_only(&connection);
        let (provider, chosen_model) = match model {
            Some((provider, model)) => (provider, Some(model)),
            None => (self.agent_settings.provider.clone(), None),
        };
        if self.provider_account(&provider).is_some()
            && local_only
            && self.provider_locality(&provider) == Locality::Cloud
        {
            return Err(local_needed(&provider));
        }
        if self.provider_account(&provider).is_none() {
            return Err(Refused { message: no_address(&provider), needs_settings: true });
        }
        let mut config = self.agent_settings.config();
        if let Some(model) = chosen_model.map(|model| model.trim().to_string()).filter(|model| !model.is_empty()) {
            config.model = model;
        }
        if config.model.is_empty() {
            return Err(Refused { message: refusal("agent.no_model"), needs_settings: true });
        }
        let redacted = redact_prose(text);
        let tier = self.tool_tier(&connection);
        Ok(Plan {
            endpoint: self.provider_endpoint(&provider),
            provider,
            provider_epoch: self.agent_run.provider_epoch,
            text: redacted.text,
            redactions: redacted.total,
            mode: if tier == Some(Tier::Prod) { Mode::Ask } else { self.apply_policy(&connection, mode) },
            tier,
            rules: self.path_rules_for(&connection),
            local_only,
            runner,
            connection,
            config,
        })
    }

    pub(crate) fn agent_send(
        &mut self, agent: AgentId, session: SessionId, text: String, mode: Mode, model: Option<(ProviderId, String)>,
    ) {
        let plan = match self.plan_agent_send(agent, session, &text, mode, model) {
            Ok(plan) => plan,
            Err(refused) => return self.refuse_agent(agent, refused),
        };
        let generation = self.next_agent_generation();
        let (provider, provider_epoch) = (plan.provider.clone(), plan.provider_epoch);
        let account = self.provider_account(&provider).unwrap_or_default();
        let connection = plan.connection.clone();
        let bound = self.agent_run.agents.entry(agent).or_insert(Bound {
            session,
            generation,
            provider_epoch,
            provider: provider.clone(),
            destination: None,
            agent: None,
            history: Vec::new(),
            phase: Phase::Idle,
            cards: Cards::default(),
            remembered: HashSet::new(),
            decline_note: Arc::default(),
            sudo_password: Arc::default(),
            commands: HashSet::new(),
            connection,
            saved: None,
            restored: false,
        });
        let (endpoint, model) = (plan.endpoint.clone(), plan.config.model.clone());
        bound.generation = generation;
        bound.phase = Phase::Starting(Box::new(plan));
        let secrets = self.secrets.clone();
        let make = self.agent_run.make.clone();
        let idle = Idle { agent, generation, internal: self.internal.clone() };
        let chatgpt = self.agent_run.chatgpt.clone();
        self.tasks.spawn("agent-key", Scope::Session(session), move |_| async move {
            let key = key_for(provider.kind(), &account, &secrets, chatgpt).await;
            let keyed = match key {
                Some(key) => Some(prepare(make, provider.kind(), endpoint, key, model).await),
                None => None,
            };
            let _ = idle.internal.send(Internal::AgentReady { agent, generation, provider: keyed });
        });
    }

    pub(crate) fn agent_ready(&mut self, agent: AgentId, generation: u64, keyed: KeyedProvider) {
        let Some(mut bound) = self.agent_run.agents.remove(&agent) else {
            return;
        };
        if bound.generation == generation
            && let Phase::Starting(plan) = std::mem::replace(&mut bound.phase, Phase::Idle)
        {
            self.start_agent(agent, &mut bound, *plan, keyed);
        }
        if !bound.is_unused() {
            self.agent_run.agents.insert(agent, bound);
        }
    }

    fn admit(&self, plan: &Plan, prepared: &Prepared) -> Result<AgentConfig, Refused> {
        let provider = &plan.provider;
        let model = plan.config.model.as_str();
        let local_only = plan.local_only || self.local_model_only(&plan.connection);
        let moved = || plan.endpoint != self.provider_endpoint(provider);
        if local_only && (prepared.provider.locality() == Locality::Cloud || moved()) {
            return Err(local_needed(provider));
        }
        let found = match &prepared.model {
            Some(Err(error)) if local_only => {
                let reason = redact_text(&error.to_string()).text;
                let message = naming("agent.model_unchecked", &[("model", model), ("reason", &reason)]);
                return Err(Refused { message, needs_settings: true });
            }
            Some(Ok(found)) => Some(found),
            _ => None,
        };
        if local_only && found.is_some_and(|found| found.remote) {
            return Err(Refused { message: naming("agent.remote_model", &[("model", model)]), needs_settings: true });
        }
        if found.is_some_and(|found| found.tools == Some(false)) {
            return Err(Refused { message: naming("agent.no_tools", &[("model", model)]), needs_settings: true });
        }
        let Some(endpoint) = &plan.endpoint else {
            return Ok(plan.config.clone());
        };
        let window = found.and_then(|found| found.context).unwrap_or(endpoint.context_window);
        fit_to_context(plan.config.clone(), window).ok_or_else(|| {
            let values = [
                ("model", model),
                ("size", &window.to_string()),
                ("minimum", &MIN_CONTEXT_WINDOW.to_string()),
                ("provider", &provider.to_string().replace(':', ".")),
            ];
            Refused { message: naming("agent.context_small", &values), needs_settings: true }
        })
    }

    fn start_agent(&mut self, agent: AgentId, bound: &mut Bound, plan: Plan, keyed: KeyedProvider) {
        let provider_kind = plan.provider.kind();
        let prepared = match keyed {
            None => return self.agent_needs_settings(agent, missing_key(provider_kind)),
            Some(Err(error)) => {
                return self.emit(Event::AgentFailed { agent, message: failure_text(provider_kind, &error).into() });
            }
            Some(Ok(prepared)) => prepared,
        };
        let config = match self.admit(&plan, &prepared) {
            Ok(config) => AgentConfig { context: chat_context(&plan, self.now()), ..config },
            Err(refused) => return self.refuse_agent(agent, refused),
        };
        if let Some(Err(error)) = &prepared.model {
            return self.emit(Event::AgentFailed { agent, message: failure_text(provider_kind, error).into() });
        }
        let destination = Destination {
            provider: plan.provider.to_string(),
            address: plan.endpoint.as_ref().map(|endpoint| endpoint.address.as_str().to_string()),
            local: prepared.provider.locality() == Locality::Local,
            remote_model: matches!(&prepared.model, Some(Ok(found)) if found.remote),
        };
        let (provider_id, provider) = (plan.provider, prepared.provider);
        let environment = environment_of(plan.tier).to_string();
        let generation = self.next_agent_generation();
        let production = plan.tier == Some(Tier::Prod);
        let user = self.connection_entry(&plan.connection).map(|entry| entry.username).unwrap_or_default();
        let (internal, connection) = (self.internal.clone(), plan.connection.clone());
        let approver = Approver::new(internal, agent, generation, connection, production, user);
        let sink = self.tool_run.audit_sink();
        let audited = Arc::new(AuditedProvider::new(
            provider,
            provider_id.clone(),
            sink.clone(),
            plan.connection.clone(),
            environment.clone(),
        ));
        let desk = self.book.sessions.get(&bound.session).map(|live| {
            Arc::new(CoreDesk {
                internal: self.internal.clone(),
                connection: plan.connection.clone(),
                session: bound.session,
                local: self.host.local_fs.clone(),
                remote: live.fs.clone(),
            }) as Arc<dyn Desk>
        });
        let tools = Arc::new(
            CoreToolHost::new(
                self.tool_run.broker(),
                plan.connection.clone(),
                plan.tier,
                plan.mode,
                Arc::new(super::host::sudo::SudoRunner::new(plan.runner, bound.sudo_password.clone())),
                plan.rules,
                Arc::new(approver.clone()),
            )
            .with_desk(desk)
            .with_decline_note(bound.decline_note.clone()),
        );
        let gate = Arc::new(CoreResultGate::new(plan.tier, plan.mode, sink, plan.connection, environment, approver));
        let provider_epoch = plan.provider_epoch;
        let unmoved = bound.provider_epoch == provider_epoch && bound.destination.as_ref() == Some(&destination);
        let history = if unmoved { bound.history.clone() } else { Vec::new() };
        if !unmoved {
            bound.remembered.clear();
            bound.saved = None;
            if std::mem::take(&mut bound.restored) {
                self.emit(Event::AgentContextDropped { agent });
            }
        }
        let started = Agent::new(audited, tools, gate, config)
            .with_messages(history)
            .and_then(|fresh| Ok((fresh.send(plan.text)?, fresh)));
        let Ok((mut handle, fresh)) = started else {
            return self.agent_needs_settings(agent, refusal("agent.no_model"));
        };
        if plan.redactions > 0 {
            self.emit(Event::AgentInputRedacted { agent, count: plan.redactions });
        }
        let events = std::mem::replace(&mut handle.events, mpsc::channel(1).1);
        bound.generation = generation;
        bound.provider_epoch = provider_epoch;
        bound.provider = provider_id;
        bound.destination = Some(destination);
        bound.phase = Phase::Running(handle);
        bound.cards = Cards::default();
        bound.agent = Some(fresh);
        let idle = Idle { agent, generation, internal: self.internal.clone() };
        self.tasks.spawn("agent-run", Scope::Session(bound.session), move |_| forward(events, idle));
    }

    pub(crate) fn agent_event(&mut self, agent: AgentId, generation: u64, event: AgentEvent) {
        let Some(bound) = self.agent_run.agents.get_mut(&agent).filter(|bound| bound.generation == generation) else {
            return;
        };
        if matches!(event, AgentEvent::Failed(_) | AgentEvent::Finished(_)) {
            discard_cards(&self.events, agent, bound);
        }
        let relist = match &event {
            AgentEvent::ToolStarted { id, name, .. } if porthmos_broker::changes_server(name) => {
                bound.commands.insert(id.clone());
                None
            }
            AgentEvent::ToolFinished { id, .. } => bound.commands.remove(id).then_some(bound.session),
            _ => None,
        };
        let ended = matches!(event, AgentEvent::Failed(_) | AgentEvent::Finished(_));
        if ended {
            bound.settle();
        }
        let rejected = matches!(&event, AgentEvent::Failed(error) if error.kind == ErrorKind::Auth)
            && bound.provider.kind() == ProviderKind::Copilot;
        let event = match event {
            AgentEvent::Failed(error) => {
                Event::AgentFailed { agent, message: failure_text(bound.provider.kind(), &error).into() }
            }
            event => Event::Agent { agent, event },
        };
        if ended {
            self.keep_agent(agent);
        }
        self.emit(event);
        if rejected {
            self.copilot_sign_out(false);
        }
        if let Some(session) = relist {
            self.emit(Event::LocationChanged { location: Location::Session(session) });
        }
    }

    pub(crate) fn agent_idle(&mut self, agent: AgentId, generation: u64) {
        let Some(bound) = self.agent_run.agents.get_mut(&agent).filter(|bound| bound.generation == generation) else {
            return;
        };
        let was_idle = matches!(bound.phase, Phase::Idle);
        discard_cards(&self.events, agent, bound);
        bound.settle();
        if !was_idle {
            self.keep_agent(agent);
            self.agent_cancelled(agent);
        }
    }

    fn keep_agent(&mut self, agent: AgentId) {
        if let Some(mut bound) = self.agent_run.agents.remove(&agent) {
            self.keep_conversation(&mut bound);
            self.agent_run.agents.insert(agent, bound);
        }
    }

    pub(crate) fn agent_cancel(&mut self, agent: AgentId) {
        let generation = self.next_agent_generation();
        let Some(bound) = self.agent_run.agents.get_mut(&agent) else {
            return;
        };
        match &bound.phase {
            Phase::Running(handle) => {
                handle.cancel();
                discard_cards(&self.events, agent, bound);
            }
            Phase::Starting(_) => {
                bound.phase = Phase::Idle;
                bound.generation = generation;
                self.agent_cancelled(agent);
            }
            Phase::Idle => {}
        }
    }

    pub(crate) fn agent_reset(&mut self, agent: AgentId) {
        let Some(bound) = self.agent_run.agents.get_mut(&agent) else {
            return;
        };
        if matches!(bound.phase, Phase::Idle) {
            bound.agent = None;
            bound.history.clear();
            bound.remembered.clear();
            bound.saved = None;
            bound.restored = false;
        } else {
            self.agent_refused(agent, refusal("agent.busy"));
        }
    }

    pub(crate) fn lose_agents_of(&mut self, session: SessionId) {
        let mut lost: Vec<AgentId> = self
            .agent_run
            .agents
            .iter()
            .filter(|(_, bound)| bound.session == session)
            .map(|(&agent, _)| agent)
            .collect();
        lost.sort_unstable();
        for agent in lost {
            let Some(mut removed) = self.agent_run.agents.remove(&agent) else {
                continue;
            };
            let running = !matches!(removed.phase, Phase::Idle);
            if let Phase::Running(handle) = &removed.phase {
                handle.cancel();
            }
            discard_cards(&self.events, agent, &mut removed);
            if running {
                removed.settle();
                self.keep_conversation(&mut removed);
                self.agent_cancelled(agent);
            }
        }
    }

    pub(crate) fn agent_asked(
        &mut self, agent: AgentId, generation: u64, question: Question, reply: oneshot::Sender<ConsentAnswer>,
    ) {
        let id = self.agent_run.last_card + 1;
        let Some(bound) = self.agent_run.agents.get_mut(&agent).filter(|bound| bound.generation == generation) else {
            return;
        };
        if let Body::Run { command, rememberable: true, .. } = &question.body
            && bound.remembered.contains(if super::approval::reads(&question.tool) {
                super::approval::READS_KEY
            } else {
                command.as_str()
            })
        {
            let _ = reply.send(ConsentAnswer::Remembered);
            return;
        }
        let first = bound.cards.is_empty();
        if !bound.cards.push(id, question, reply) {
            return;
        }
        self.agent_run.last_card = id;
        self.show_cards(agent, first);
    }

    pub(crate) fn agent_decide(
        &mut self, agent: AgentId, card: CardId, answer: CardAnswer, reason: Option<String>,
        sudo_password: Option<crate::Passphrase>,
    ) {
        let Some(bound) = self.agent_run.agents.get_mut(&agent) else {
            return;
        };
        if answer == CardAnswer::Decline
            && let Some(reason) = reason
                .map(|reason| {
                    redact_prose(reason.trim()).text.chars().take(MAX_DECLINE_REASON_CHARS).collect::<String>()
                })
                .filter(|reason| !reason.is_empty())
        {
            *bound.decline_note.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reason);
        }
        // Placed before the answer goes out, because the command may start the moment it does.
        let given = sudo_password.filter(|password| answer != CardAnswer::Decline && !password.as_str().is_empty());
        let place = |value| *bound.sudo_password.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = value;
        place(given);
        let Some(remember) = bound.cards.answer(card, answer) else {
            place(None);
            return;
        };
        bound.remembered.extend(remember.map(|command| command.as_str().to_string()));
        bound.cards.answer_remembered(&bound.remembered);
        self.show_cards(agent, true);
    }

    pub(crate) fn agent_card_expired(&mut self, agent: AgentId, card: CardId) {
        if self
            .agent_run
            .agents
            .get_mut(&agent)
            .is_some_and(|bound| bound.cards.answer(card, CardAnswer::Decline).is_some())
        {
            self.emit(Event::AgentApprovalExpired { agent });
            self.show_cards(agent, true);
        }
    }

    fn show_cards(&mut self, agent: AgentId, new_head: bool) {
        let Some(bound) = self.agent_run.agents.get_mut(&agent) else {
            return;
        };
        if let Phase::Running(handle) = &bound.phase {
            handle.hold(!bound.cards.is_empty());
        }
        let card = bound.cards.head(bound.provider.clone());
        let waiting = bound.cards.len();
        if let Some(id) = card.as_ref().filter(|_| new_head).map(|card| card.id) {
            let internal = self.internal.clone();
            let answered = bound.cards.time_front();
            self.tasks.spawn("agent-card", Scope::Session(bound.session), move |_| async move {
                tokio::select! {
                    () = tokio::time::sleep(CARD_EXPIRY) => {
                        let _ = internal.send(Internal::AgentCardExpired { agent, card: id });
                    }
                    _ = answered => {}
                }
            });
        }
        self.emit(Event::AgentApproval { agent, card, waiting });
    }

    pub(crate) fn chatgpt_sign_in(&mut self) {
        let Some(chatgpt) = self.agent_run.chatgpt.clone() else {
            let error = Some(sign_in_failure(&SignInError::Network));
            return self.emit(Event::ChatGptSignInEnded { error });
        };
        let (replace, replaced) = oneshot::channel();
        self.agent_run.signing_in = Some(replace);
        let events = self.events.clone();
        let secrets = self.secrets.clone();
        self.tasks.spawn("chatgpt-sign-in", Scope::Background, move |_| async move {
            let attempt = async {
                let pending = chatgpt.begin_sign_in().await?;
                let url = SignInUrl::new(pending.url().to_string());
                let _ = events.send(Event::ChatGptSignInStarted { url });
                chatgpt.finish_sign_in(pending, SIGN_IN_WAIT).await
            };
            let outcome = tokio::select! {
                _ = replaced => return,
                outcome = attempt => outcome,
            };
            let error = outcome.as_ref().err().map(sign_in_failure);
            let _ = events.send(Event::ChatGptSignInEnded { error });
            if outcome.is_ok() {
                let provider = ProviderId::from(ProviderKind::ChatGpt);
                let session_only = secrets.cached(&account(&provider)).is_some();
                let _ = events.send(Event::ProviderKeySaved { provider, session_only });
            }
        });
    }

    pub(crate) fn chatgpt_sign_out(&mut self) {
        self.agent_run.signing_in = None;
        let Some(chatgpt) = self.agent_run.chatgpt.clone() else {
            return;
        };
        let events = self.events.clone();
        let reporter = self.reporter.clone();
        self.tasks.spawn("chatgpt-sign-out", Scope::Background, move |_| async move {
            if let Err(error) = chatgpt.sign_out().await {
                tracing::warn!("revoking the ChatGPT sign-in failed: {error}");
                reporter.report(Severity::Warning, i18n::text("chatgpt.revoke_failed"));
            }
            let provider = ProviderKind::ChatGpt.into();
            let _ = events.send(Event::ProviderKeySaved { provider, session_only: false });
        });
    }

    #[cfg(test)]
    pub(crate) fn use_chatgpt_endpoints(&mut self, endpoints: ChatGptEndpoints) {
        let store = KeyringSignIn { secrets: self.secrets.clone(), reporter: self.reporter.clone() };
        self.agent_run.chatgpt = chatgpt_account(endpoints, store);
    }

    #[cfg(test)]
    pub(crate) fn make_providers_with(
        &mut self, locality: impl Fn(ProviderKind) -> Locality + Send + Sync + 'static,
        make: impl Fn(
            ProviderKind,
            Option<Endpoint>,
            porthmos_provider::Secret,
        ) -> Result<Arc<dyn porthmos_provider::Provider>, ProviderError>
        + Send
        + Sync
        + 'static,
    ) {
        self.agent_run.locality = Arc::new(locality);
        self.agent_run.make = Arc::new(make);
    }
}

mod saved;
#[cfg(test)]
mod tests;

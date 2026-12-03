use std::{collections::HashMap, sync::Arc, time::Duration};

use porthmos_agent::{Agent, AgentConfig, AgentEvent, FinishReason, RunHandle};
use porthmos_broker::Tier;
use porthmos_provider::{
    AnthropicProvider, ChatGptAccount, ChatGptEndpoints, ErrorKind, Locality, OpenAiProvider, Provider, ProviderError,
    ProviderId, ProviderKind, Registration, RegistrationStore, Secret, SignInError, StaticKey, Timeouts,
};
use porthmos_redact::{PathRules, redact_text};
use porthmos_vfs::CommandRunner;
use tokio::sync::{
    mpsc::{self, UnboundedSender},
    oneshot,
};
use zeroize::Zeroizing;

use super::approval::{Approver, CARD_EXPIRY, Cards, Question};
use super::{
    audited::{AuditedProvider, NOT_RECORDED},
    gate::CoreResultGate,
    host::CoreToolHost,
};
use crate::{
    Message, Severity,
    config::default_agent_model,
    engine::{
        AgentId, CardId, Engine, Event, Internal, ProviderKey, ProviderStatus, RequestId, SessionId, SignInUrl,
        report::Reporter,
    },
    i18n,
    secrets::{SecretKey, Secrets},
    tasks::Scope,
};

const PROVIDERS: [ProviderKind; 3] = [ProviderKind::Anthropic, ProviderKind::OpenAi, ProviderKind::ChatGpt];
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

pub(crate) type ProviderMaker =
    Arc<dyn Fn(ProviderKind, Secret) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync>;

pub(crate) type LocalityOf = Arc<dyn Fn(ProviderKind) -> Locality + Send + Sync>;

pub(crate) type KeyedProvider = Option<Result<Arc<dyn Provider>, ProviderError>>;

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
    locality: LocalityOf,
    make: ProviderMaker,
    chatgpt: Option<Arc<ChatGptAccount>>,
    signing_in: Option<oneshot::Sender<()>>,
}

impl AgentRun {
    pub(crate) fn new(secrets: Secrets, reporter: Reporter) -> Self {
        let chatgpt = chatgpt_account(ChatGptEndpoints::default(), KeyringSignIn { secrets, reporter });
        let tokens = chatgpt.clone();
        Self {
            agents: HashMap::new(),
            generation: 0,
            provider_epoch: 0,
            last_card: 0,
            locality: Arc::new(real_locality),
            make: Arc::new(move |kind, key| real_provider(kind, key, tokens.clone())),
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
    agent: Option<Agent>,
    history: Vec<porthmos_provider::Message>,
    phase: Phase,
    cards: Cards,
}

impl Bound {
    fn settle(&mut self) {
        self.phase = Phase::Idle;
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
    provider_epoch: u64,
    text: String,
    redactions: usize,
    connection: String,
    tier: Option<Tier>,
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

fn real_locality(kind: ProviderKind) -> Locality {
    match kind {
        ProviderKind::Anthropic
        | ProviderKind::OpenAi
        | ProviderKind::ChatGpt
        | ProviderKind::Ollama
        | ProviderKind::LmStudio
        | ProviderKind::LlamaCpp
        | ProviderKind::Compatible => Locality::Cloud,
    }
}

fn real_provider(
    kind: ProviderKind, key: Secret, chatgpt: Option<Arc<ChatGptAccount>>,
) -> Result<Arc<dyn Provider>, ProviderError> {
    Ok(match kind {
        ProviderKind::Anthropic => Arc::new(AnthropicProvider::new(key, None, Timeouts::default())?),
        ProviderKind::OpenAi => {
            Arc::new(OpenAiProvider::new(Arc::new(StaticKey::new(key)), None, Timeouts::default())?)
        }
        ProviderKind::ChatGpt => {
            let account = chatgpt.ok_or_else(|| ProviderError::new(ErrorKind::Network, None, "not available"))?;
            let base = account.api_base().to_string();
            Arc::new(OpenAiProvider::chatgpt_plan(account, Some(base), Timeouts::default())?)
        }
        ProviderKind::Ollama | ProviderKind::LmStudio | ProviderKind::LlamaCpp | ProviderKind::Compatible => {
            return Err(ProviderError::new(ErrorKind::Network, None, "not available"));
        }
    })
}

fn account(provider: &ProviderId) -> String {
    SecretKey::Provider { name: provider.to_string() }.account()
}

async fn read_key(secrets: &Secrets, account: &str) -> Option<Zeroizing<String>> {
    if let Some(key) = secrets.cached(account) {
        return Some(key);
    }
    let key = secrets.lookup(account, true).await;
    secrets.uncache(account);
    key
}

async fn key_for(
    kind: ProviderKind, id: &ProviderId, secrets: &Secrets, chatgpt: Option<Arc<ChatGptAccount>>,
) -> Option<Zeroizing<String>> {
    match kind {
        ProviderKind::ChatGpt => match chatgpt {
            Some(chatgpt) if chatgpt.signed_in().await => Some(Zeroizing::new(String::new())),
            _ => None,
        },
        _ => read_key(secrets, &account(id)).await,
    }
}

fn missing_key(kind: ProviderKind) -> Message {
    Message::new(match kind {
        ProviderKind::ChatGpt => i18n::text("agent.not_signed_in"),
        _ => i18n::text_with("agent.no_key", &[("provider", kind.name())]),
    })
}

fn without_key(text: String, key: &str) -> String {
    if key.is_empty() { text } else { text.replace(key, "[redacted]") }
}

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

fn failure_text(provider: ProviderKind, error: &ProviderError) -> String {
    let reason = redact_text(&error.to_string()).text;
    match error.kind {
        ErrorKind::Auth if provider == ProviderKind::ChatGpt => {
            i18n::text_with("agent.chatgpt_auth_failed", &[("reason", &reason)])
        }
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

    fn agent_cancelled(&self, agent: AgentId) {
        self.emit(Event::Agent { agent, event: AgentEvent::Finished(FinishReason::Cancelled) });
    }

    fn next_agent_generation(&mut self) -> u64 {
        self.agent_run.generation += 1;
        self.agent_run.generation
    }

    fn plan_agent_send(&self, agent: AgentId, session: SessionId, text: &str) -> Result<Plan, Refused> {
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
        let provider = self.agent_settings.provider.clone();
        if local_only && (self.agent_run.locality)(provider.kind()) == Locality::Cloud {
            return Err(refused("agent.cloud_blocked"));
        }
        let config = self.agent_settings.config();
        if config.model.is_empty() {
            return Err(Refused { message: refusal("agent.no_model"), needs_settings: true });
        }
        let redacted = redact_text(text);
        Ok(Plan {
            provider,
            provider_epoch: self.agent_run.provider_epoch,
            text: redacted.text,
            redactions: redacted.total,
            tier: self.tool_tier(&connection),
            rules: self.path_rules_for(&connection),
            local_only,
            runner,
            connection,
            config,
        })
    }

    pub(crate) fn agent_send(&mut self, agent: AgentId, session: SessionId, text: String) {
        let plan = match self.plan_agent_send(agent, session, &text) {
            Ok(plan) => plan,
            Err(refused) if refused.needs_settings => return self.agent_needs_settings(agent, refused.message),
            Err(refused) => return self.agent_refused(agent, refused.message),
        };
        let generation = self.next_agent_generation();
        let (provider, provider_epoch) = (plan.provider.clone(), plan.provider_epoch);
        let bound = self.agent_run.agents.entry(agent).or_insert(Bound {
            session,
            generation,
            provider_epoch,
            provider: provider.clone(),
            agent: None,
            history: Vec::new(),
            phase: Phase::Idle,
            cards: Cards::default(),
        });
        bound.generation = generation;
        bound.phase = Phase::Starting(Box::new(plan));
        let secrets = self.secrets.clone();
        let make = self.agent_run.make.clone();
        let idle = Idle { agent, generation, internal: self.internal.clone() };
        let chatgpt = self.agent_run.chatgpt.clone();
        self.tasks.spawn("agent-key", Scope::Session(session), move |_| async move {
            let key = key_for(provider.kind(), &provider, &secrets, chatgpt).await;
            let keyed = key.map(|key| make(provider.kind(), Secret::new(String::clone(&key))));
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

    fn start_agent(&mut self, agent: AgentId, bound: &mut Bound, plan: Plan, keyed: KeyedProvider) {
        let provider_id = plan.provider;
        let provider_kind = provider_id.kind();
        let provider = match keyed {
            None => return self.agent_needs_settings(agent, missing_key(provider_kind)),
            Some(Err(error)) => {
                return self.emit(Event::AgentFailed { agent, message: failure_text(provider_kind, &error).into() });
            }
            Some(Ok(provider)) => provider,
        };
        let local_only = plan.local_only || self.local_model_only(&plan.connection);
        if local_only && provider.locality() == Locality::Cloud {
            return self.agent_refused(agent, refusal("agent.cloud_blocked"));
        }
        let environment = environment_of(plan.tier).to_string();
        let generation = self.next_agent_generation();
        let approver = Approver::new(self.internal.clone(), agent, generation, plan.connection.clone());
        let sink = self.tool_run.audit_sink();
        let audited = Arc::new(AuditedProvider::new(
            provider,
            provider_id.clone(),
            sink.clone(),
            plan.connection.clone(),
            environment.clone(),
        ));
        let tools = Arc::new(CoreToolHost::new(
            self.tool_run.broker(),
            plan.connection.clone(),
            plan.tier,
            plan.runner,
            plan.rules,
            Arc::new(approver.clone()),
        ));
        let gate = Arc::new(CoreResultGate::new(plan.tier, sink, plan.connection, environment, approver));
        let provider_epoch = plan.provider_epoch;
        let history = if bound.provider_epoch == provider_epoch { bound.history.clone() } else { Vec::new() };
        let started = Agent::new(audited, tools, gate, plan.config)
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
        match event {
            AgentEvent::Failed(error) => {
                bound.settle();
                let message = failure_text(bound.provider.kind(), &error).into();
                self.emit(Event::AgentFailed { agent, message });
            }
            event => {
                if matches!(event, AgentEvent::Finished(_)) {
                    bound.settle();
                }
                self.emit(Event::Agent { agent, event });
            }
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
            self.agent_cancelled(agent);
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
                self.agent_cancelled(agent);
            }
        }
    }

    pub(crate) fn agent_asked(
        &mut self, agent: AgentId, generation: u64, question: Question, reply: oneshot::Sender<bool>,
    ) {
        let id = self.agent_run.last_card + 1;
        let Some(bound) = self.agent_run.agents.get_mut(&agent).filter(|bound| bound.generation == generation) else {
            return;
        };
        let first = bound.cards.is_empty();
        if !bound.cards.push(id, question, reply) {
            return;
        }
        self.agent_run.last_card = id;
        self.show_cards(agent, first);
    }

    pub(crate) fn agent_decide(&mut self, agent: AgentId, card: CardId, allow: bool) {
        if self.agent_run.agents.get_mut(&agent).is_some_and(|bound| bound.cards.answer(card, allow)) {
            self.show_cards(agent, true);
        }
    }

    pub(crate) fn agent_card_expired(&mut self, agent: AgentId, card: CardId) {
        if self.agent_run.agents.get_mut(&agent).is_some_and(|bound| bound.cards.answer(card, false)) {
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

    pub(crate) fn set_provider_key(&mut self, provider: ProviderId, key: ProviderKey) {
        if provider.kind() == ProviderKind::ChatGpt {
            return;
        }
        let secrets = self.secrets.clone();
        let events = self.events.clone();
        let reporter = self.reporter.clone();
        self.tasks.spawn("provider-key", Scope::Background, move |_| async move {
            let account = account(&provider);
            let name = &provider.to_string();
            let key = key.expose().trim();
            if key.is_empty() {
                if let Err(error) = secrets.forget(&account, true).await {
                    let cause = error.to_string();
                    let text = i18n::text_with("keyring.remove_failed", &[("name", name), ("cause", &cause)]);
                    reporter.report(Severity::Warning, text);
                    return;
                }
                let _ = events.send(Event::ProviderKeySaved { provider, session_only: false });
                return;
            }
            let session_only = match secrets.save(&account, key).await {
                Ok(true) => {
                    secrets.uncache(&account);
                    false
                }
                Ok(false) => {
                    let text = i18n::text_with("agent.key_session_only", &[("provider", name)]);
                    reporter.report(Severity::Info, text);
                    true
                }
                Err(error) => {
                    let cause = error.to_string();
                    let text = i18n::text_with("keyring.save_failed", &[("name", name), ("cause", &cause)]);
                    reporter.report(Severity::Warning, text);
                    true
                }
            };
            let _ = events.send(Event::ProviderKeySaved { provider, session_only });
        });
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

    pub(crate) fn list_models(&self, provider: ProviderId, request: RequestId) {
        let secrets = self.secrets.clone();
        let events = self.events.clone();
        let make = self.agent_run.make.clone();
        let chatgpt = self.agent_run.chatgpt.clone();
        self.tasks.spawn("list-models", Scope::Background, move |_| async move {
            let kind = provider.kind();
            let key = key_for(kind, &provider, &secrets, chatgpt).await;
            let needs_key = key.is_none();
            let outcome = match key {
                None => Err(missing_key(kind)),
                Some(key) => {
                    let models = match make(kind, Secret::new(String::clone(&key))) {
                        Ok(made) => made.models().await,
                        Err(error) => Err(error),
                    };
                    models.map_err(|error| without_key(failure_text(kind, &error), &key).into())
                }
            };
            let _ = events.send(Event::Models { provider, request, outcome, needs_key });
        });
    }

    pub(crate) fn list_providers(&self) {
        let secrets = self.secrets.clone();
        let events = self.events.clone();
        let settings = self.agent_settings.clone();
        let locality_of = self.agent_run.locality.clone();
        let chatgpt = self.agent_run.chatgpt.clone();
        self.tasks.spawn("list-providers", Scope::Background, move |_| async move {
            let mut statuses = Vec::new();
            for provider in PROVIDERS {
                let configured = match (provider, &chatgpt) {
                    (ProviderKind::ChatGpt, Some(chatgpt)) => chatgpt.signed_in().await,
                    (ProviderKind::ChatGpt, None) => false,
                    _ => read_key(&secrets, &account(&provider.into())).await.is_some(),
                };
                let model = if ProviderId::from(provider) == settings.provider {
                    settings.effective_model()
                } else {
                    default_agent_model(provider)
                };
                statuses.push(ProviderStatus {
                    provider: provider.into(),
                    configured,
                    model: model.to_string(),
                    locality: locality_of(provider),
                });
            }
            let _ = events.send(Event::Providers(statuses));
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
        make: impl Fn(ProviderKind, Secret) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync + 'static,
    ) {
        self.agent_run.locality = Arc::new(locality);
        self.agent_run.make = Arc::new(make);
    }
}

#[cfg(test)]
mod tests;

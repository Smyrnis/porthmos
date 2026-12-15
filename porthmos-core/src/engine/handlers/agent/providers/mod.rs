use std::{sync::Arc, time::Duration};

use porthmos_agent::AgentConfig;
use porthmos_provider::{
    AnthropicProvider, ChatGptAccount, ChatProvider, Endpoint, ErrorKind, Locality, ModelInfo, OllamaProvider,
    OpenAiProvider, Provider, ProviderError, ProviderId, ProviderKind, Secret, StaticKey, Timeouts,
};
use tokio::sync::mpsc::UnboundedSender;
use zeroize::Zeroizing;

use super::run::failure_text;
use crate::{
    Message, Severity,
    config::{MIN_CONTEXT_WINDOW, default_agent_model},
    engine::{Engine, Event, ProviderKey, ProviderStatus, RequestId, report::Reporter},
    i18n,
    secrets::{SecretKey, Secrets},
    tasks::Scope,
};

const CLOUD: [ProviderKind; 4] =
    [ProviderKind::Anthropic, ProviderKind::OpenAi, ProviderKind::ChatGpt, ProviderKind::Copilot];
const MAX_ANSWER: u64 = 8192;
const SERVER_IDLE: Duration = Duration::from_secs(300);
const SERVER_HARD: Duration = Duration::from_secs(600);

pub(crate) type ProviderMaker =
    Arc<dyn Fn(ProviderKind, Option<Endpoint>, Secret) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync>;

pub(crate) type LocalityOf = Arc<dyn Fn(ProviderKind) -> Locality + Send + Sync>;

pub(crate) struct Prepared {
    pub(super) provider: Arc<dyn Provider>,
    pub(super) model: Option<Result<ModelInfo, ProviderError>>,
}

pub(crate) type KeyedProvider = Option<Result<Prepared, ProviderError>>;

pub(super) fn real_locality(_: ProviderKind) -> Locality {
    Locality::Cloud
}

fn unavailable() -> ProviderError {
    ProviderError::new(ErrorKind::Network, None, "not available")
}

pub(super) fn real_provider(
    kind: ProviderKind, endpoint: Option<Endpoint>, key: Secret, chatgpt: Option<Arc<ChatGptAccount>>,
) -> Result<Arc<dyn Provider>, ProviderError> {
    let patient = Timeouts { idle: SERVER_IDLE, hard: SERVER_HARD, ..Timeouts::default() };
    Ok(match kind {
        ProviderKind::Anthropic => Arc::new(AnthropicProvider::new(key, None, Timeouts::default())?),
        ProviderKind::OpenAi => {
            Arc::new(OpenAiProvider::new(Arc::new(StaticKey::new(key)), None, Timeouts::default())?)
        }
        ProviderKind::ChatGpt => {
            let account = chatgpt.ok_or_else(unavailable)?;
            let base = account.api_base().to_string();
            Arc::new(OpenAiProvider::chatgpt_plan(account, Some(base), Timeouts::default())?)
        }
        ProviderKind::Copilot => return Err(unavailable()),
        ProviderKind::Ollama => Arc::new(OllamaProvider::new(endpoint.ok_or_else(unavailable)?, Some(key), patient)?),
        ProviderKind::LmStudio | ProviderKind::LlamaCpp | ProviderKind::Compatible => {
            Arc::new(ChatProvider::new(kind, endpoint.ok_or_else(unavailable)?, Some(key), patient)?)
        }
    })
}

pub(super) fn account(provider: &ProviderId) -> String {
    SecretKey::Provider { name: provider.to_string() }.account()
}

fn server_account(provider: &ProviderId, endpoint: &Endpoint) -> String {
    SecretKey::Provider { name: format!("{provider}@{}", endpoint.address.origin()) }.account()
}

pub(super) async fn read_key(secrets: &Secrets, account: &str) -> Option<Zeroizing<String>> {
    if let Some(key) = secrets.cached(account) {
        return Some(key);
    }
    let key = secrets.lookup(account, true).await;
    secrets.uncache(account);
    key
}

pub(super) async fn key_for(
    kind: ProviderKind, account: &str, secrets: &Secrets, chatgpt: Option<Arc<ChatGptAccount>>,
) -> Option<Zeroizing<String>> {
    match kind {
        ProviderKind::ChatGpt => match chatgpt {
            Some(chatgpt) if chatgpt.signed_in().await => Some(Zeroizing::new(String::new())),
            _ => None,
        },
        _ if kind.is_server() => Some(read_key(secrets, account).await.unwrap_or_default()),
        _ => read_key(secrets, account).await,
    }
}

pub(super) fn missing_key(kind: ProviderKind) -> Message {
    Message::new(match kind {
        ProviderKind::ChatGpt => i18n::text("agent.not_signed_in"),
        ProviderKind::Copilot => i18n::text("agent.copilot_not_signed_in"),
        ProviderKind::Anthropic => i18n::text_with("agent.no_key", &[("provider", "Claude")]),
        ProviderKind::OpenAi => i18n::text_with("agent.no_key", &[("provider", "OpenAI")]),
        _ => i18n::text_with("agent.no_key", &[("provider", kind.name())]),
    })
}

pub(super) fn no_address(provider: &ProviderId) -> Message {
    Message::new(i18n::text_with("agent.no_address", &[("provider", &provider.to_string())]))
}

pub(super) fn without_key(text: String, key: &str) -> String {
    if key.is_empty() { text } else { text.replace(key, "[redacted]") }
}

fn reports_models(kind: ProviderKind) -> bool {
    matches!(kind, ProviderKind::Ollama | ProviderKind::LmStudio | ProviderKind::LlamaCpp)
}

pub(super) async fn prepare(
    make: ProviderMaker, kind: ProviderKind, endpoint: Option<Endpoint>, key: Zeroizing<String>, model: String,
) -> Result<Prepared, ProviderError> {
    let build = |endpoint: Option<Endpoint>| make(kind, endpoint, Secret::new(String::clone(&key)));
    let provider = build(endpoint.clone())?;
    if !reports_models(kind) {
        return Ok(Prepared { provider, model: None });
    }
    let found = provider.model(&model).await.map_err(|mut error| {
        error.message = without_key(error.message, &key);
        error
    });
    let window = found.as_ref().ok().and_then(|model| model.context);
    let provider = match (window, endpoint) {
        (Some(context_window), Some(endpoint)) => build(Some(Endpoint { context_window, ..endpoint }))?,
        _ => provider,
    };
    Ok(Prepared { provider, model: Some(found) })
}

pub(super) fn fit_to_context(config: AgentConfig, window: u64) -> Option<AgentConfig> {
    if window < MIN_CONTEXT_WINDOW {
        return None;
    }
    let answer = u64::from(config.max_output_tokens).min(MAX_ANSWER).min(window / 4);
    Some(AgentConfig {
        max_output_tokens: u32::try_from(answer).unwrap_or(config.max_output_tokens),
        context_limit: config.context_limit.min(window - answer),
        tool_result_bytes: config.tool_result_bytes.min(usize::try_from(window / 2).unwrap_or(usize::MAX)),
        ..config
    })
}

async fn forget_key(
    secrets: &Secrets, account: &str, provider: ProviderId, events: &UnboundedSender<Event>, reporter: &Reporter,
) {
    if let Err(error) = secrets.forget(account, true).await {
        let (name, cause) = (provider.to_string(), error.to_string());
        let text = i18n::text_with("keyring.remove_failed", &[("name", &name), ("cause", &cause)]);
        return reporter.report(Severity::Warning, text);
    }
    let _ = events.send(Event::ProviderKeySaved { provider, session_only: false });
}

impl Engine {
    pub(super) fn provider_endpoint(&self, provider: &ProviderId) -> Option<Endpoint> {
        self.provider_settings.endpoint(provider).filter(|_| provider.kind().is_server())
    }

    pub(super) fn provider_account(&self, provider: &ProviderId) -> Option<String> {
        if !provider.kind().is_server() {
            return Some(account(provider));
        }
        let endpoint = self.provider_endpoint(provider)?;
        Some(server_account(provider, &endpoint))
    }

    pub(super) fn provider_locality(&self, provider: &ProviderId) -> Locality {
        if !provider.kind().is_server() {
            return (self.agent_run.locality)(provider.kind());
        }
        self.provider_endpoint(provider).map_or(Locality::Cloud, |endpoint| endpoint.locality())
    }

    pub(crate) fn set_provider_key(&mut self, provider: ProviderId, key: ProviderKey) {
        if matches!(provider.kind(), ProviderKind::ChatGpt | ProviderKind::Copilot) {
            return;
        }
        let Some(account) = self.provider_account(&provider) else {
            return self.reporter.report(Severity::Warning, no_address(&provider).one_line());
        };
        let secrets = self.secrets.clone();
        let events = self.events.clone();
        let reporter = self.reporter.clone();
        self.tasks.spawn("provider-key", Scope::Background, move |_| async move {
            let key = key.expose().trim();
            if key.is_empty() {
                return forget_key(&secrets, &account, provider, &events, &reporter).await;
            }
            let name = &provider.to_string();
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

    pub(crate) fn remove_provider(&mut self, provider: ProviderId) {
        if !provider.kind().is_server() {
            return;
        }
        let account = self.provider_account(&provider);
        self.provider_settings.remove(&provider);
        let Some(account) = account else {
            return;
        };
        let (secrets, events, reporter) = (self.secrets.clone(), self.events.clone(), self.reporter.clone());
        self.tasks.spawn("provider-key", Scope::Background, move |_| async move {
            forget_key(&secrets, &account, provider, &events, &reporter).await;
        });
    }

    pub(crate) fn list_models(&self, provider: ProviderId, request: RequestId) {
        let Some(account) = self.provider_account(&provider) else {
            let outcome = Err(no_address(&provider));
            return self.emit(Event::Models { provider, request, outcome, needs_key: false });
        };
        let endpoint = self.provider_endpoint(&provider);
        let secrets = self.secrets.clone();
        let events = self.events.clone();
        let make = self.agent_run.make.clone();
        let chatgpt = self.agent_run.chatgpt.clone();
        self.tasks.spawn("list-models", Scope::Background, move |_| async move {
            let kind = provider.kind();
            let key = key_for(kind, &account, &secrets, chatgpt).await;
            let needs_key = key.is_none();
            let outcome = match key {
                None => Err(missing_key(kind)),
                Some(key) => {
                    let models = match make(kind, endpoint, Secret::new(String::clone(&key))) {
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
        let chatgpt = self.agent_run.chatgpt.clone();
        let cloud = CLOUD.into_iter().map(ProviderId::from);
        let providers: Vec<(ProviderId, Locality, Option<String>)> = cloud
            .chain(self.provider_settings.ids())
            .map(|provider| {
                let locality = self.provider_locality(&provider);
                let account = self.provider_account(&provider);
                (provider, locality, account)
            })
            .collect();
        self.tasks.spawn("list-providers", Scope::Background, move |_| async move {
            let mut statuses = Vec::new();
            for (provider, locality, account) in providers {
                let has_key = match (provider.kind(), &chatgpt, &account) {
                    (ProviderKind::ChatGpt, Some(chatgpt), _) => chatgpt.signed_in().await,
                    (ProviderKind::ChatGpt, None, _) | (_, _, None) => false,
                    (_, _, Some(account)) => read_key(&secrets, account).await.is_some(),
                };
                let configured = if provider.kind().is_server() { account.is_some() } else { has_key };
                let model = if provider == settings.provider {
                    settings.effective_model()
                } else {
                    default_agent_model(provider.kind())
                };
                let model = model.to_string();
                statuses.push(ProviderStatus { provider, configured, has_key, model, locality });
            }
            let _ = events.send(Event::Providers(statuses));
        });
    }
}

#[cfg(test)]
mod tests;

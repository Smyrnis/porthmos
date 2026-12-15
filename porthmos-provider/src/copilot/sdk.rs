//! The adapter to GitHub's SDK. Porthmos starts the runtime itself: the SDK's own launcher needs
//! the system's OpenSSL.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use copilot_sdk::{
    Client, ClientMode,
    handler::DenyAllHandler,
    rpc::HandlePendingToolCallRequest,
    session::Session,
    subscription::EventSubscription,
    types::{CreateSessionOptions, SystemMessageConfig, Tool},
};
use futures_util::stream;
use serde_json::{Value, json};
use tokio::process::{Child, Command};

use super::{CopilotRuntime, CopilotSession, SessionSpec, ToolAnswer};
use crate::{ErrorKind, ModelInfo, ProviderError, Secret, StopReason, TurnEvent, TurnStream, Usage};

const TOKEN_VARIABLE: &str = "COPILOT_SDK_AUTH_TOKEN";
const EVENT_BUFFER: usize = 4096;
/// Everything else, credentials above all, stays out of the runtime's environment.
const PASSED_ON: [&str; 16] = [
    "PATH",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "all_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "LANG",
    "TMPDIR",
    "TEMP",
    "SystemRoot",
];

pub struct SdkSettings {
    pub program: PathBuf,
    pub state_folder: PathBuf,
    pub working_folder: PathBuf,
    pub token: Secret,
}

fn child_env(parent: impl Iterator<Item = (OsString, OsString)>, home: &Path) -> Vec<(OsString, OsString)> {
    let mut env: Vec<_> = parent.filter(|(name, _)| PASSED_ON.iter().any(|passed| name == passed)).collect();
    for name in ["HOME", "USERPROFILE", "COPILOT_HOME"] {
        env.push((name.into(), home.into()));
    }
    env
}

fn session_config(spec: &SessionSpec) -> CreateSessionOptions {
    let mut system = SystemMessageConfig::default();
    system.mode = Some("replace".to_string());
    system.content = Some(spec.system.clone());
    let tools = spec.tools.iter().map(|tool| {
        let mut declared = Tool::default();
        declared.name.clone_from(&tool.name);
        declared.description.clone_from(&tool.description);
        // Porthmos's broker asks the user; the runtime's own permission prompt would refuse first.
        declared.skip_permission = true;
        declared.with_parameters(tool.schema.clone())
    });
    let mut config = CreateSessionOptions::default().with_model(spec.model.clone());
    config.system_message = Some(system);
    config.tools.definitions = Some(tools.collect());
    config.tools.available_tools = Some(spec.tools.iter().map(|tool| tool.name.clone()).collect());
    config.events.streaming = Some(true);
    config.events.buffer_capacity = Some(EVENT_BUFFER);
    config.permissions.on_request = Some(Arc::new(DenyAllHandler));
    config.enable_config_discovery = Some(false);
    config.github.telemetry_enabled = Some(false);
    config
}

struct Step {
    events: Vec<Result<TurnEvent, ProviderError>>,
    /// A call id and the runtime's id for the request, needed to answer it.
    request: Option<(String, String)>,
    ended: bool,
}

/// One turn's worth of runtime events.
struct Translator {
    tools: HashSet<String>,
    expected: HashSet<String>,
    streamed: bool,
}

fn classify(data: &Value) -> ProviderError {
    let kind = match data["errorType"].as_str().unwrap_or_default() {
        "authentication" => ErrorKind::Auth,
        "authorization" | "policy" => ErrorKind::NotEligible,
        "quota" | "session_limits" => ErrorKind::UsageLimit,
        "rate_limit" => ErrorKind::RateLimited { retry_after: None },
        "capacity" => ErrorKind::Overloaded,
        "context_limit" => ErrorKind::ContextTooLong,
        _ => ErrorKind::Network,
    };
    let status = data["statusCode"].as_u64().and_then(|status| u16::try_from(status).ok());
    ProviderError::new(kind, status, data["message"].as_str().unwrap_or_default())
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

impl Translator {
    fn new(tools: HashSet<String>) -> Self {
        Self { tools, expected: HashSet::new(), streamed: false }
    }

    fn translate(&mut self, kind: &str, agent: Option<&str>, data: &Value) -> Step {
        let mut step = Step { events: Vec::new(), request: None, ended: false };
        if agent.is_some() {
            return step;
        }
        match kind {
            "assistant.message_delta" => {
                self.streamed = true;
                step.events.push(Ok(TurnEvent::TextDelta(text(&data["deltaContent"]))));
            }
            "assistant.usage" => {
                if let Some(model) = data["model"].as_str() {
                    step.events.push(Ok(TurnEvent::Model(model.to_string())));
                }
                let count = |name: &str| data[name].as_u64().unwrap_or_default();
                step.events.push(Ok(TurnEvent::Usage(Usage {
                    input_tokens: count("inputTokens"),
                    output_tokens: count("outputTokens"),
                    cached_input_tokens: count("cacheReadTokens"),
                })));
            }
            "assistant.message" => {
                let content = text(&data["content"]);
                if !std::mem::take(&mut self.streamed) && !content.is_empty() {
                    step.events.push(Ok(TurnEvent::TextDelta(content)));
                }
                // A call to a tool we did not offer is refused by the runtime, which then carries on.
                let asked = data["toolRequests"].as_array().map(Vec::as_slice).unwrap_or_default();
                let ours = asked.iter().filter(|call| self.tools.contains(call["name"].as_str().unwrap_or_default()));
                self.expected = ours.map(|call| text(&call["toolCallId"])).collect();
            }
            "external_tool.requested" => {
                let id = text(&data["toolCallId"]);
                step.request = Some((id.clone(), text(&data["requestId"])));
                self.expected.remove(&id);
                let name = text(&data["toolName"]);
                let arguments = data.get("arguments").cloned().unwrap_or_else(|| json!({}));
                step.events.push(Ok(TurnEvent::ToolCall { id, name, arguments }));
                if self.expected.is_empty() {
                    step.events.push(Ok(TurnEvent::Done(StopReason::ToolUse)));
                    step.ended = true;
                }
            }
            "session.idle" => {
                step.events.push(Ok(TurnEvent::Done(StopReason::EndTurn)));
                step.ended = true;
            }
            "session.error" => {
                step.events.push(Err(classify(data)));
                step.ended = true;
            }
            _ => {}
        }
        step
    }
}

fn unreachable_runtime(error: impl std::fmt::Display) -> ProviderError {
    ProviderError::new(ErrorKind::Network, None, format!("the Copilot program did not answer: {error}"))
}

type Requests = Arc<Mutex<HashMap<String, String>>>;

/// Stops the runtime's turn when the stream is dropped before it ends.
struct Streaming {
    session: Arc<Session>,
    events: EventSubscription,
    translator: Translator,
    requests: Requests,
    queued: std::collections::VecDeque<Result<TurnEvent, ProviderError>>,
    over: bool,
}

impl Drop for Streaming {
    fn drop(&mut self) {
        if !self.over
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let session = self.session.clone();
            runtime.spawn(async move {
                let _ = session.abort().await;
            });
        }
    }
}

impl Streaming {
    async fn next(mut self) -> Option<(Result<TurnEvent, ProviderError>, Self)> {
        loop {
            if let Some(event) = self.queued.pop_front() {
                return Some((event, self));
            }
            if self.over {
                return None;
            }
            match self.events.recv().await {
                Ok(event) => {
                    let step = self.translator.translate(&event.event_type, event.agent_id.as_deref(), &event.data);
                    if let Some((call, request)) = step.request {
                        self.requests.lock().unwrap_or_else(PoisonError::into_inner).insert(call, request);
                    }
                    self.over = step.ended;
                    self.queued.extend(step.events);
                }
                Err(error) => {
                    self.over = true;
                    self.queued.push_back(Err(unreachable_runtime(error)));
                }
            }
        }
    }
}

struct SdkSession {
    session: Arc<Session>,
    client: Client,
    tools: HashSet<String>,
    requests: Requests,
}

impl SdkSession {
    fn stream(&self, events: EventSubscription) -> TurnStream {
        let state = Streaming {
            session: self.session.clone(),
            events,
            translator: Translator::new(self.tools.clone()),
            requests: self.requests.clone(),
            queued: std::collections::VecDeque::new(),
            over: false,
        };
        Box::pin(stream::unfold(state, Streaming::next))
    }
}

#[async_trait]
impl CopilotSession for SdkSession {
    async fn send(&self, message: String) -> Result<TurnStream, ProviderError> {
        // Subscribed first, so that nothing is missed.
        let events = self.session.subscribe();
        self.session.send(message).await.map_err(unreachable_runtime)?;
        Ok(self.stream(events))
    }

    async fn answer(&self, answers: Vec<ToolAnswer>) -> Result<TurnStream, ProviderError> {
        let events = self.session.subscribe();
        for answer in answers {
            let request = self.requests.lock().unwrap_or_else(PoisonError::into_inner).remove(&answer.id);
            let request = request.ok_or_else(|| unreachable_runtime("it no longer waits for this tool"))?;
            let text = if answer.is_error { format!("The tool failed: {}", answer.text) } else { answer.text };
            let reply: HandlePendingToolCallRequest =
                serde_json::from_value(json!({"requestId": request, "result": text})).map_err(unreachable_runtime)?;
            self.session.rpc().tools().handle_pending_tool_call(reply).await.map_err(unreachable_runtime)?;
        }
        Ok(self.stream(events))
    }

    async fn close(&self) {
        let _ = self.session.abort().await;
        let _ = self.session.disconnect().await;
        let _ = self.client.delete_session(self.session.id()).await;
    }
}

struct Running {
    client: Client,
    child: Child,
}

pub struct SdkRuntime {
    settings: SdkSettings,
    running: tokio::sync::Mutex<Option<Running>>,
    #[cfg(test)]
    test_model: Option<String>,
}

impl SdkRuntime {
    pub fn new(settings: SdkSettings) -> Self {
        Self {
            settings,
            running: tokio::sync::Mutex::new(None),
            #[cfg(test)]
            test_model: None,
        }
    }

    pub async fn shutdown(&self) {
        if let Some(mut running) = self.running.lock().await.take() {
            let _ = running.client.stop().await;
            let _ = running.child.kill().await;
        }
    }

    async fn launch(&self) -> Result<Running, ProviderError> {
        let settings = &self.settings;
        for folder in [&settings.state_folder, &settings.working_folder] {
            std::fs::create_dir_all(folder).map_err(unreachable_runtime)?;
        }
        let mut command = Command::new(&settings.program);
        command
            .args(["--server", "--stdio", "--no-auto-update", "--no-auto-login"])
            .current_dir(&settings.working_folder)
            .env_clear()
            .envs(child_env(std::env::vars_os(), &settings.state_folder))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let token = settings.token.expose();
        if !token.is_empty() {
            command.args(["--auth-token-env", TOKEN_VARIABLE]).env(TOKEN_VARIABLE, token);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(unreachable_runtime)?;
        let (Some(reader), Some(writer)) = (child.stdout.take(), child.stdin.take()) else {
            return Err(unreachable_runtime("it has no pipes"));
        };
        let client = Client::from_streams(ClientMode::Empty, reader, writer, settings.working_folder.clone())
            .map_err(unreachable_runtime)?;
        client.verify_protocol_version().await.map_err(unreachable_runtime)?;
        Ok(Running { client, child })
    }

    /// Starts the runtime on first use, and again if it has died.
    async fn client(&self) -> Result<Client, ProviderError> {
        let mut running = self.running.lock().await;
        if let Some(one) = running.as_mut()
            && matches!(one.child.try_wait(), Ok(None))
        {
            return Ok(one.client.clone());
        }
        let launched = self.launch().await?;
        let client = launched.client.clone();
        *running = Some(launched);
        Ok(client)
    }

    #[cfg(test)]
    fn with_test_model(mut self, base_url: String) -> Self {
        self.test_model = Some(base_url);
        self
    }

    fn config(&self, spec: &SessionSpec) -> CreateSessionOptions {
        #[allow(unused_mut)]
        let mut config = session_config(spec);
        #[cfg(test)]
        if let Some(base_url) = &self.test_model {
            let mut provider = copilot_sdk::types::NamedProviderConfig::new("test", format!("{base_url}/v1"));
            provider.provider_type = Some("openai".to_string());
            provider.wire_api = Some("completions".to_string());
            provider.bearer_token = Some("x".to_string());
            config.inference.providers = Some(vec![provider]);
            config.inference.default_provider = Some(Some("test".to_string()));
            config.github.capi = Some(copilot_sdk::types::CapiSessionOptions::new().with_enabled(false));
        }
        config
    }
}

#[async_trait]
impl CopilotRuntime for SdkRuntime {
    async fn open(&self, spec: &SessionSpec) -> Result<Box<dyn CopilotSession>, ProviderError> {
        let client = self.client().await?;
        let session = client.create_session(self.config(spec)).await.map_err(unreachable_runtime)?;
        Ok(Box::new(SdkSession {
            session: Arc::new(session),
            client,
            tools: spec.tools.iter().map(|tool| tool.name.clone()).collect(),
            requests: Requests::default(),
        }))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let listed = self.client().await?.list_models().await.map_err(unreachable_runtime)?;
        let auto = ModelInfo { id: super::COPILOT_AUTO_MODEL.to_string(), tools: Some(true), ..ModelInfo::default() };
        let others = listed.into_iter().filter(|model| model.id != super::COPILOT_AUTO_MODEL).map(|model| {
            let window = model.capabilities.limits.and_then(|limits| limits.max_context_window_tokens);
            ModelInfo {
                id: model.id,
                display_name: Some(model.name),
                context: window.and_then(|window| u64::try_from(window).ok()),
                ..ModelInfo::default()
            }
        });
        Ok(std::iter::once(auto).chain(others).collect())
    }
}

#[cfg(test)]
#[path = "sdk_tests.rs"]
mod tests;

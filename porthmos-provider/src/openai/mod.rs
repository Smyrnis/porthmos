use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use tokio::time::{Instant, timeout_at};
use zeroize::Zeroizing;

use crate::http::{fetch_models, over_time_limit, plan_kind, send_before};
use crate::mapping::{EventMapper, turn_events};
use crate::secret::scrub;
use crate::{
    Block, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, Secret, SseEvent,
    StopReason, Timeouts, TokenSource, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage, client, events,
};

const DEFAULT_BASE_URL: &str = "https://api.openai.com";
const MAX_OPEN_FUNCTION_CALLS: usize = 64;
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;
const TOOL_NAMESPACE: &str = "porthmos";
pub const CHATGPT_AUTO_MODEL: &str = "auto";

pub struct OpenAiProvider {
    tokens: Arc<dyn TokenSource>,
    base_url: String,
    timeouts: Timeouts,
    http: reqwest::Client,
    kind: ProviderKind,
    first_model: OnceCell<String>,
}

impl std::fmt::Debug for OpenAiProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("OpenAiProvider").field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

impl OpenAiProvider {
    pub fn new(
        tokens: Arc<dyn TokenSource>, base_url: Option<String>, timeouts: Timeouts,
    ) -> Result<Self, ProviderError> {
        let base_url = base_url.as_deref().unwrap_or(DEFAULT_BASE_URL).trim_end_matches('/').to_string();
        let (kind, first_model) = (ProviderKind::OpenAi, OnceCell::new());
        Ok(Self { http: client(&timeouts)?, tokens, base_url, timeouts, kind, first_model })
    }

    pub fn chatgpt_plan(
        tokens: Arc<dyn TokenSource>, base_url: Option<String>, timeouts: Timeouts,
    ) -> Result<Self, ProviderError> {
        Ok(Self { kind: ProviderKind::ChatGpt, ..Self::new(tokens, base_url, timeouts)? })
    }

    async fn model_for(&self, requested: &str) -> Result<String, ProviderError> {
        if self.kind != ProviderKind::ChatGpt || requested != CHATGPT_AUTO_MODEL {
            return Ok(requested.to_string());
        }
        let first = self.first_model.get_or_try_init(|| async {
            let listed = self.models().await?.into_iter().next();
            let none = || ProviderError::new(ErrorKind::InvalidRequest, None, "the plan lists no model");
            listed.map(|model| model.id).ok_or_else(none)
        });
        first.await.cloned()
    }

    async fn refused(&self, error: ProviderError, token: &Secret) -> ProviderError {
        if error.status == Some(401) {
            self.tokens.rejected().await;
        }
        scrub(error, token)
    }

    async fn authorized(
        &self, method: Method, path: &str, deadline: Instant,
    ) -> Result<(RequestBuilder, Secret), ProviderError> {
        let token = timeout_at(deadline, self.tokens.bearer())
            .await
            .map_err(|_| over_time_limit())?
            .map_err(|error| ProviderError::new(error.kind, error.status, error.message))?;
        let bearer = Zeroizing::new(format!("Bearer {}", token.expose()));
        let mut value = HeaderValue::from_str(&bearer).map_err(|_| {
            ProviderError::new(ErrorKind::InvalidRequest, None, "the token contains characters that cannot be sent")
        })?;
        value.set_sensitive(true);
        let builder = self.http.request(method, format!("{}{path}", self.base_url)).header(AUTHORIZATION, value);
        Ok((builder, token))
    }
}

#[async_trait]
impl Provider for OpenAiProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn locality(&self) -> Locality {
        Locality::Cloud
    }

    async fn turn(&self, mut request: TurnRequest) -> Result<TurnStream, ProviderError> {
        request.model = self.model_for(&request.model).await?;
        let deadline = Instant::now() + self.timeouts.hard;
        let (builder, token) = self.authorized(Method::POST, "/v1/responses", deadline).await?;
        let builder =
            builder.header(CONTENT_TYPE, "application/json").body(request_body(&request, self.kind).to_string());
        let (response, remaining) = match send_before(builder, deadline).await {
            Ok(sent) => sent,
            Err(error) => return Err(self.refused(error, &token).await),
        };
        let budget = Timeouts { hard: remaining, ..self.timeouts.clone() };
        let mapper = StreamMapper { plan: self.kind == ProviderKind::ChatGpt, ..StreamMapper::default() };
        let stream =
            turn_events(events(response, &budget), mapper).map(move |item| item.map_err(|error| scrub(error, &token)));
        Ok(Box::pin(stream))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let deadline = Instant::now() + self.timeouts.hard;
        let (builder, token) = self.authorized(Method::GET, "/v1/models", deadline).await?;
        match fetch_models(builder, deadline).await {
            Ok(models) if self.kind == ProviderKind::OpenAi => Ok(chat_models(models)),
            Ok(models) => Ok(models),
            Err(error) => Err(self.refused(error, &token).await),
        }
    }
}

const NOT_CHAT: [&str; 11] = [
    "audio",
    "babbage",
    "dall-e",
    "davinci",
    "embedding",
    "image",
    "moderation",
    "realtime",
    "sora",
    "transcribe",
    "tts",
];

fn chat_models(mut models: Vec<ModelInfo>) -> Vec<ModelInfo> {
    models.retain(|model| !model.id.starts_with("whisper") && !NOT_CHAT.iter().any(|part| model.id.contains(part)));
    models.sort_by(|first, second| first.id.cmp(&second.id));
    models
}

fn protocol(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

fn resent_call_ids(message: &Message, own: ProviderKind) -> Vec<&str> {
    message
        .content
        .iter()
        .filter_map(|block| match block {
            Block::Opaque { provider, json } if *provider == own && json["type"] == "function_call" => {
                json["call_id"].as_str()
            }
            _ => None,
        })
        .collect()
}

fn input_items(message: &Message, own: ProviderKind) -> Vec<Value> {
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    let resent = resent_call_ids(message, own);
    message
        .content
        .iter()
        .filter_map(|block| {
            Some(match block {
                Block::Text(text) if text.is_empty() => return None,
                Block::Text(text) => json!({"role": role, "content": text}),
                Block::ToolUse { id, .. } if resent.contains(&id.as_str()) => return None,
                Block::ToolUse { id, name, arguments } => {
                    json!({"type": "function_call", "call_id": id, "name": name, "arguments": arguments.to_string()})
                }
                Block::ToolResult { id, text, .. } => {
                    json!({"type": "function_call_output", "call_id": id, "output": text})
                }
                Block::Opaque { provider, json } if *provider == own => json.clone(),
                Block::Opaque { .. } => return None,
            })
        })
        .collect()
}

fn tool_json(tool: &ToolDef) -> Value {
    json!({"type": "function", "name": tool.name, "description": tool.description, "parameters": tool.schema})
}

fn request_body(request: &TurnRequest, own: ProviderKind) -> Value {
    let input: Vec<Value> = request.messages.iter().flat_map(|message| input_items(message, own)).collect();
    let mut body = json!({
        "model": request.model,
        "input": input,
        "stream": true,
        "store": false,
        "include": ["reasoning.encrypted_content"],
    });
    let plan = own == ProviderKind::ChatGpt;
    if !plan {
        body["max_output_tokens"] = json!(request.max_output_tokens);
    }
    if !request.system.is_empty() {
        body["instructions"] = json!(request.system);
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request.tools.iter().map(tool_json).collect();
        body["tools"] = if plan {
            json!([{
                "type": "namespace",
                "name": TOOL_NAMESPACE,
                "description": "Read-only tools for the connected server.",
                "tools": tools,
            }])
        } else {
            json!(tools)
        };
    }
    body
}

fn stream_error(error: &Value) -> ProviderError {
    let kind = [&error["code"], &error["type"]]
        .into_iter()
        .find_map(|field| match field.as_str()? {
            "context_length_exceeded" => Some(ErrorKind::ContextTooLong),
            "rate_limit_exceeded" => Some(ErrorKind::RateLimited { retry_after: None }),
            "invalid_api_key" | "authentication" => Some(ErrorKind::Auth),
            "server_error" | "overloaded" => Some(ErrorKind::Overloaded),
            "invalid_request_error" | "subscription_sharing_unsupported_capability" => Some(ErrorKind::InvalidRequest),
            "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
                Some(ErrorKind::Overloaded)
            }
            "subscription_sharing_invalid_user" => Some(ErrorKind::Auth),
            code => plan_kind(code),
        })
        .unwrap_or(ErrorKind::Protocol);
    ProviderError::new(kind, None, error["message"].as_str().unwrap_or("the provider reported an error mid-stream"))
}

fn usage_of(response: &Value) -> Usage {
    let usage = &response["usage"];
    Usage {
        input_tokens: usage["input_tokens"].as_u64().unwrap_or_default(),
        output_tokens: usage["output_tokens"].as_u64().unwrap_or_default(),
        cached_input_tokens: usage["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or_default(),
    }
}

fn output_index(data: &Value) -> Result<u64, ProviderError> {
    data["output_index"].as_u64().ok_or_else(|| protocol("an output item event had no output index"))
}

fn tool_call(item: &Value, plan: bool) -> Result<TurnEvent, ProviderError> {
    let field =
        |name: &str| item[name].as_str().map(str::to_string).ok_or_else(|| protocol("a function call was incomplete"));
    let arguments = field("arguments")?;
    if arguments.len() > MAX_TOOL_ARGUMENT_BYTES {
        return Err(protocol("function call arguments exceeded the size limit"));
    }
    let arguments = if arguments.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&arguments).map_err(|_| protocol("function call arguments were not valid JSON"))?
    };
    let name = field("name")?;
    let bare = name.strip_prefix(TOOL_NAMESPACE).and_then(|rest| rest.strip_prefix('.')).filter(|_| plan);
    let name = bare.map(str::to_string).unwrap_or(name);
    Ok(TurnEvent::ToolCall { id: field("call_id")?, name, arguments })
}

#[derive(Default)]
struct StreamMapper {
    open_calls: BTreeSet<u64>,
    called: bool,
    stopped: bool,
    plan: bool,
}

impl StreamMapper {
    fn call_started(&mut self, data: &Value) -> Result<(), ProviderError> {
        if self.open_calls.len() >= MAX_OPEN_FUNCTION_CALLS {
            return Err(protocol("the response opened too many function calls at once"));
        }
        if !self.open_calls.insert(output_index(data)?) {
            return Err(protocol("a function call was started twice"));
        }
        Ok(())
    }

    fn item_done(&mut self, data: &Value) -> Result<Vec<TurnEvent>, ProviderError> {
        let item = &data["item"];
        match item["type"].as_str() {
            Some("function_call") => {
                if !self.open_calls.remove(&output_index(data)?) {
                    return Err(protocol("a function call finished that was never started"));
                }
                self.called = true;
                Ok(vec![tool_call(item, self.plan)?, TurnEvent::Opaque(item.clone())])
            }
            Some("reasoning") => Ok(vec![TurnEvent::Opaque(item.clone())]),
            _ => Ok(Vec::new()),
        }
    }

    fn finish(&mut self, response: &Value, completed: bool) -> Result<Vec<TurnEvent>, ProviderError> {
        if completed && !self.open_calls.is_empty() {
            return Err(protocol("the response completed with a function call still open"));
        }
        let reason = match response["incomplete_details"]["reason"].as_str() {
            Some("max_output_tokens") => StopReason::MaxTokens,
            Some("content_filter") => StopReason::Refusal,
            Some(_) => StopReason::Other,
            None if !completed => StopReason::Other,
            None if self.called => StopReason::ToolUse,
            None => StopReason::EndTurn,
        };
        self.stopped = true;
        Ok(vec![TurnEvent::Usage(usage_of(response)), TurnEvent::Done(reason)])
    }
}

impl EventMapper for StreamMapper {
    const ENDED_EARLY: &'static str = "the response ended before response.completed";

    fn stopped(&self) -> bool {
        self.stopped
    }

    fn map(&mut self, event: &SseEvent) -> Result<Vec<TurnEvent>, ProviderError> {
        let data: Value =
            serde_json::from_str(&event.data).map_err(|_| protocol("a stream event was not valid JSON"))?;
        match data["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(text) = data["delta"].as_str().filter(|text| !text.is_empty()) {
                    return Ok(vec![TurnEvent::TextDelta(text.to_string())]);
                }
            }
            "response.output_item.added" if data["item"]["type"] == "function_call" => self.call_started(&data)?,
            "response.output_item.done" => return self.item_done(&data),
            "response.completed" => return self.finish(&data["response"], true),
            "response.incomplete" => return self.finish(&data["response"], false),
            "response.failed" => return Err(stream_error(&data["response"]["error"])),
            "error" => return Err(stream_error(data.get("error").filter(|error| error.is_object()).unwrap_or(&data))),
            _ => {}
        }
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests;

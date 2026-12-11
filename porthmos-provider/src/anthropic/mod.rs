use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::http::{fetch_models, send_before};
use crate::mapping::{EventMapper, turn_events};
use crate::secret::scrub;
use crate::{
    Block, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, Secret, SseEvent,
    StopReason, Timeouts, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage, client, events,
};

const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2023-06-01";
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;
const MAX_OPEN_ARGUMENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_OPEN_TOOL_BLOCKS: usize = 64;

#[derive(Debug)]
pub struct AnthropicProvider {
    key: Secret,
    base_url: String,
    timeouts: Timeouts,
    http: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(key: Secret, base_url: Option<String>, timeouts: Timeouts) -> Result<Self, ProviderError> {
        let base_url = base_url.as_deref().unwrap_or(DEFAULT_BASE_URL).trim_end_matches('/').to_string();
        Ok(Self { http: client(&timeouts)?, key, base_url, timeouts })
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, ProviderError> {
        let mut key = HeaderValue::from_str(self.key.expose()).map_err(|_| {
            ProviderError::new(ErrorKind::InvalidRequest, None, "the API key contains characters that cannot be sent")
        })?;
        key.set_sensitive(true);
        Ok(self
            .http
            .request(method, format!("{}{path}", self.base_url))
            .header("x-api-key", key)
            .header("anthropic-version", API_VERSION))
    }

    async fn start_turn(&self, request: &TurnRequest) -> Result<TurnStream, ProviderError> {
        let builder = self
            .request(Method::POST, "/v1/messages")?
            .header(CONTENT_TYPE, "application/json")
            .body(request_body(request).to_string());
        let (response, remaining) = send_before(builder, Instant::now() + self.timeouts.hard).await?;
        let budget = Timeouts { hard: remaining, ..self.timeouts.clone() };
        let key = self.key.clone();
        let stream = turn_events(events(response, &budget), StreamMapper::default())
            .map(move |item| item.map_err(|error| scrub(error, &key)));
        Ok(Box::pin(stream))
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        fetch_models(self.request(Method::GET, "/v1/models?limit=1000")?, Instant::now() + self.timeouts.hard).await
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn locality(&self) -> Locality {
        Locality::Cloud
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        self.start_turn(&request).await.map_err(|error| scrub(error, &self.key))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.list_models().await.map_err(|error| scrub(error, &self.key))
    }
}

fn protocol(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

fn ephemeral() -> Value {
    json!({"type": "ephemeral"})
}

fn mark_for_cache(value: Option<&mut Value>) {
    if let Some(Value::Object(object)) = value {
        object.insert("cache_control".to_string(), ephemeral());
    }
}

fn block_json(block: &Block) -> Option<Value> {
    Some(match block {
        Block::Text(text) if text.is_empty() => return None,
        Block::Text(text) => json!({"type": "text", "text": text}),
        Block::ToolUse { id, name, arguments } => {
            json!({"type": "tool_use", "id": id, "name": name, "input": arguments})
        }
        Block::ToolResult { id, text, is_error } => {
            json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": is_error})
        }
        Block::Opaque { provider: ProviderKind::Anthropic, json } => json.clone(),
        Block::Opaque { .. } => return None,
    })
}

fn message_json(message: &Message) -> Option<Value> {
    let content: Vec<Value> = message.content.iter().filter_map(block_json).collect();
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    (!content.is_empty()).then(|| json!({"role": role, "content": content}))
}

fn tool_json(tool: &ToolDef) -> Value {
    json!({"name": tool.name, "description": tool.description, "input_schema": tool.schema})
}

fn request_body(request: &TurnRequest) -> Value {
    let mut messages: Vec<Value> = request.messages.iter().filter_map(message_json).collect();
    mark_for_cache(
        messages
            .last_mut()
            .and_then(|message| message.get_mut("content"))
            .and_then(Value::as_array_mut)
            .and_then(|content| content.last_mut()),
    );
    let mut tools: Vec<Value> = request.tools.iter().map(tool_json).collect();
    mark_for_cache(tools.last_mut());
    let mut body = json!({
        "model": request.model,
        "max_tokens": request.max_output_tokens,
        "stream": true,
        "messages": messages,
    });
    if !request.system.is_empty() {
        body["system"] = json!([{"type": "text", "text": request.system, "cache_control": ephemeral()}]);
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    body
}

struct PendingTool {
    id: String,
    name: String,
    arguments: String,
}

impl PendingTool {
    fn finish(self) -> Result<TurnEvent, ProviderError> {
        let arguments = if self.arguments.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&self.arguments).map_err(|_| protocol("tool call arguments were not valid JSON"))?
        };
        Ok(TurnEvent::ToolCall { id: self.id, name: self.name, arguments })
    }
}

#[derive(Default)]
struct RawUsage {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_creation: u64,
}

impl RawUsage {
    fn update(&mut self, usage: &Value) {
        let fields = [
            ("input_tokens", &mut self.input),
            ("output_tokens", &mut self.output),
            ("cache_read_input_tokens", &mut self.cache_read),
            ("cache_creation_input_tokens", &mut self.cache_creation),
        ];
        for (field, slot) in fields {
            if let Some(value) = usage.get(field).and_then(Value::as_u64) {
                *slot = value;
            }
        }
    }

    fn shared(&self) -> Usage {
        Usage {
            input_tokens: self.input.saturating_add(self.cache_read).saturating_add(self.cache_creation),
            output_tokens: self.output,
            cached_input_tokens: self.cache_read,
        }
    }
}

#[derive(Default)]
struct StreamMapper {
    tools: BTreeMap<u64, PendingTool>,
    open_argument_bytes: usize,
    usage: RawUsage,
    stop_reason: Option<StopReason>,
    stopped: bool,
}

fn block_index(data: &Value) -> Result<u64, ProviderError> {
    data["index"].as_u64().ok_or_else(|| protocol("a content block event had no index"))
}

fn text_field(value: &Value, field: &str) -> Result<String, ProviderError> {
    value[field].as_str().map(str::to_string).ok_or_else(|| protocol("a tool call had no id or name"))
}

fn stop_reason(reason: Option<&str>) -> StopReason {
    match reason {
        Some("end_turn" | "stop_sequence") => StopReason::EndTurn,
        Some("tool_use") => StopReason::ToolUse,
        Some("max_tokens") => StopReason::MaxTokens,
        Some("refusal") => StopReason::Refusal,
        _ => StopReason::Other,
    }
}

fn stream_error(error: &Value) -> ProviderError {
    let kind = match error["type"].as_str().unwrap_or_default() {
        "overloaded_error" => ErrorKind::Overloaded,
        "rate_limit_error" => ErrorKind::RateLimited { retry_after: None },
        "authentication_error" | "permission_error" => ErrorKind::Auth,
        "invalid_request_error" => ErrorKind::InvalidRequest,
        "api_error" => ErrorKind::Network,
        _ => ErrorKind::Protocol,
    };
    ProviderError::new(kind, None, error["message"].as_str().unwrap_or("the provider reported an error mid-stream"))
}

impl EventMapper for StreamMapper {
    const ENDED_EARLY: &'static str = "the response ended before message_stop";

    fn stopped(&self) -> bool {
        self.stopped
    }

    fn map(&mut self, event: &SseEvent) -> Result<Vec<TurnEvent>, ProviderError> {
        let data: Value =
            serde_json::from_str(&event.data).map_err(|_| protocol("a stream event was not valid JSON"))?;
        match data["type"].as_str().unwrap_or_default() {
            "message_start" => self.usage.update(&data["message"]["usage"]),
            "content_block_start" => {
                let block = &data["content_block"];
                match block["type"].as_str() {
                    Some("tool_use") => {
                        let tool = PendingTool {
                            id: text_field(block, "id")?,
                            name: text_field(block, "name")?,
                            arguments: String::new(),
                        };
                        if self.tools.len() >= MAX_OPEN_TOOL_BLOCKS {
                            return Err(protocol("the response opened too many tool calls at once"));
                        }
                        let index = block_index(&data)?;
                        if self.tools.contains_key(&index) {
                            return Err(protocol("a tool call was started twice"));
                        }
                        self.tools.insert(index, tool);
                    }
                    Some("text") => {
                        if let Some(text) = block["text"].as_str().filter(|text| !text.is_empty()) {
                            return Ok(vec![TurnEvent::TextDelta(text.to_string())]);
                        }
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                let delta = &data["delta"];
                match delta["type"].as_str() {
                    Some("text_delta") => {
                        if let Some(text) = delta["text"].as_str() {
                            return Ok(vec![TurnEvent::TextDelta(text.to_string())]);
                        }
                    }
                    Some("input_json_delta") => {
                        let fragment = delta["partial_json"].as_str().unwrap_or_default();
                        let tool = self
                            .tools
                            .get_mut(&block_index(&data)?)
                            .ok_or_else(|| protocol("a tool argument fragment arrived for an unknown block"))?;
                        if tool.arguments.len() + fragment.len() > MAX_TOOL_ARGUMENT_BYTES
                            || self.open_argument_bytes + fragment.len() > MAX_OPEN_ARGUMENT_BYTES
                        {
                            return Err(protocol("tool call arguments exceeded the size limit"));
                        }
                        tool.arguments.push_str(fragment);
                        self.open_argument_bytes += fragment.len();
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some(tool) = self.tools.remove(&block_index(&data)?) {
                    self.open_argument_bytes -= tool.arguments.len();
                    return Ok(vec![tool.finish()?]);
                }
            }
            "message_delta" => {
                self.usage.update(&data["usage"]);
                self.stop_reason = Some(stop_reason(data["delta"]["stop_reason"].as_str()));
            }
            "message_stop" => {
                if !self.tools.is_empty() {
                    return Err(protocol("the response stopped with a tool call still open"));
                }
                self.stopped = true;
                let done = self.stop_reason.unwrap_or(StopReason::Other);
                return Ok(vec![TurnEvent::Usage(self.usage.shared()), TurnEvent::Done(done)]);
            }
            "error" => return Err(stream_error(&data["error"])),
            _ => {}
        }
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests;

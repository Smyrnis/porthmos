use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};
use zeroize::Zeroizing;

use crate::http::{fetch_models, over_time_limit, send_before};
use crate::mapping::{EventMapper, turn_events};
use crate::secret::scrub;
use crate::{
    Block, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, Secret, SseEvent,
    StopReason, Timeouts, TokenSource, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage, client, events,
};

const DEFAULT_BASE_URL: &str = "https://api.openai.com";
const MAX_OPEN_FUNCTION_CALLS: usize = 64;
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;

pub struct OpenAiProvider {
    tokens: Arc<dyn TokenSource>,
    base_url: String,
    timeouts: Timeouts,
    http: reqwest::Client,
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
        Ok(Self { http: client(&timeouts)?, tokens, base_url, timeouts })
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
        ProviderKind::OpenAi
    }

    fn locality(&self) -> Locality {
        Locality::Cloud
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let deadline = Instant::now() + self.timeouts.hard;
        let (builder, token) = self.authorized(Method::POST, "/v1/responses", deadline).await?;
        let builder = builder.header(CONTENT_TYPE, "application/json").body(request_body(&request).to_string());
        let (response, remaining) = send_before(builder, deadline).await.map_err(|error| scrub(error, &token))?;
        let budget = Timeouts { hard: remaining, ..self.timeouts.clone() };
        let stream = turn_events(events(response, &budget), StreamMapper::default())
            .map(move |item| item.map_err(|error| scrub(error, &token)));
        Ok(Box::pin(stream))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let deadline = Instant::now() + self.timeouts.hard;
        let (builder, token) = self.authorized(Method::GET, "/v1/models", deadline).await?;
        fetch_models(builder, deadline).await.map_err(|error| scrub(error, &token))
    }
}

fn protocol(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

fn resent_call_ids(message: &Message) -> Vec<&str> {
    message
        .content
        .iter()
        .filter_map(|block| match block {
            Block::Opaque { provider: ProviderKind::OpenAi, json } if json["type"] == "function_call" => {
                json["call_id"].as_str()
            }
            _ => None,
        })
        .collect()
}

fn input_items(message: &Message) -> Vec<Value> {
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    let resent = resent_call_ids(message);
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
                Block::Opaque { provider: ProviderKind::OpenAi, json } => json.clone(),
                Block::Opaque { .. } => return None,
            })
        })
        .collect()
}

fn tool_json(tool: &ToolDef) -> Value {
    json!({"type": "function", "name": tool.name, "description": tool.description, "parameters": tool.schema})
}

fn request_body(request: &TurnRequest) -> Value {
    let input: Vec<Value> = request.messages.iter().flat_map(input_items).collect();
    let mut body = json!({
        "model": request.model,
        "input": input,
        "stream": true,
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "max_output_tokens": request.max_output_tokens,
    });
    if !request.system.is_empty() {
        body["instructions"] = json!(request.system);
    }
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(tool_json).collect();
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
            "invalid_request_error" => Some(ErrorKind::InvalidRequest),
            _ => None,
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

fn tool_call(item: &Value) -> Result<TurnEvent, ProviderError> {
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
    Ok(TurnEvent::ToolCall { id: field("call_id")?, name: field("name")?, arguments })
}

#[derive(Default)]
struct StreamMapper {
    open_calls: BTreeSet<u64>,
    called: bool,
    stopped: bool,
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
                Ok(vec![tool_call(item)?, TurnEvent::Opaque(item.clone())])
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

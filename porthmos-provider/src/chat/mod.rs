use async_trait::async_trait;
use reqwest::Method;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};

use crate::http::parse_models;
use crate::mapping::{EventMapper, MAX_OPEN_FUNCTION_CALLS, MAX_TOOL_ARGUMENT_BYTES};
use crate::server::{Server, calls_so_far, fits_context, protocol, stream_error};
use crate::{
    Block, Endpoint, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, Secret, SseEvent,
    SseParser, StopReason, Timeouts, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage,
};

pub struct ChatProvider {
    kind: ProviderKind,
    server: Server,
}

impl std::fmt::Debug for ChatProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ChatProvider").field("kind", &self.kind).field("server", &self.server).finish()
    }
}

impl ChatProvider {
    pub fn new(
        kind: ProviderKind, endpoint: Endpoint, key: Option<Secret>, timeouts: Timeouts,
    ) -> Result<Self, ProviderError> {
        Ok(Self { kind, server: Server::new(endpoint, key, timeouts)? })
    }

    fn path(&self, path: &str) -> String {
        match self.kind {
            ProviderKind::Compatible => path.to_string(),
            _ => format!("/v1{path}"),
        }
    }
}

#[async_trait]
impl Provider for ChatProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn locality(&self) -> Locality {
        self.server.endpoint().locality()
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let body = request_body(&request).to_string();
        fits_context(&body, request.max_output_tokens, self.server.endpoint().context_window)?;
        let builder = self
            .server
            .request(Method::POST, &self.path("/chat/completions"))?
            .header(CONTENT_TYPE, "application/json")
            .body(body);
        let seen_ids = used_ids(&request.messages);
        let mapper = ChatMapper { numbered: calls_so_far(&request.messages), seen_ids, ..ChatMapper::default() };
        self.server.stream(builder, SseParser::new(), mapper).await
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let deadline = self.server.deadline();
        let window = self.server.endpoint().context_window;
        let get = async |path: &str| {
            let builder = self.server.request(Method::GET, path)?;
            self.server.json(builder, deadline).await
        };
        match self.kind {
            ProviderKind::LmStudio => lm_studio_models(&get("/api/v1/models").await?, window),
            ProviderKind::LlamaCpp => {
                let listed = parse_models(&get(&self.path("/models")).await?)?;
                let props = get("/props").await?;
                let size = props["default_generation_settings"]["n_ctx"].as_u64().unwrap_or(window);
                Ok(sized(listed, size))
            }
            _ => Ok(sized(parse_models(&get(&self.path("/models")).await?)?, window)),
        }
    }
}

fn sized(models: Vec<ModelInfo>, context: u64) -> Vec<ModelInfo> {
    models.into_iter().map(|model| ModelInfo { context: Some(context), ..model }).collect()
}

fn lm_studio_models(listing: &Value, window: u64) -> Result<Vec<ModelInfo>, ProviderError> {
    let not_understood = || protocol("the model list was not understood");
    let models = listing["models"].as_array().ok_or_else(not_understood)?;
    models
        .iter()
        .filter(|model| model["type"] == "llm")
        .map(|model| {
            let loaded = model["loaded_instances"][0]["config"]["context_length"].as_u64();
            let capped = || model["max_context_length"].as_u64().map(|maximum| maximum.min(window));
            Ok(ModelInfo {
                id: model["key"].as_str().ok_or_else(not_understood)?.to_string(),
                display_name: model["display_name"].as_str().map(str::to_string),
                context: loaded.or_else(capped),
                tools: model["capabilities"]["trained_for_tool_use"].as_bool(),
                remote: false,
            })
        })
        .collect()
}

fn message_items(message: &Message) -> Vec<Value> {
    let mut items = Vec::new();
    let mut text = String::new();
    let mut calls = Vec::new();
    for block in &message.content {
        match block {
            Block::Text(part) => text.push_str(part),
            Block::ToolUse { id, name, arguments } => calls.push(json!({
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()},
            })),
            Block::ToolResult { id, text, .. } => {
                items.push(json!({"role": "tool", "tool_call_id": id, "content": text}));
            }
            Block::Opaque { .. } => {}
        }
    }
    if !text.is_empty() || !calls.is_empty() {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        let mut item = json!({"role": role, "content": text});
        if !calls.is_empty() {
            item["tool_calls"] = json!(calls);
        }
        items.push(item);
    }
    items
}

fn tool_json(tool: &ToolDef) -> Value {
    let function = json!({"name": tool.name, "description": tool.description, "parameters": tool.schema});
    json!({"type": "function", "function": function})
}

fn request_body(request: &TurnRequest) -> Value {
    let system = (!request.system.is_empty()).then(|| json!({"role": "system", "content": request.system}));
    let messages: Vec<Value> = system.into_iter().chain(request.messages.iter().flat_map(message_items)).collect();
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true},
        "max_tokens": request.max_output_tokens,
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(tool_json).collect::<Vec<_>>());
    }
    body
}

fn used_ids(messages: &[Message]) -> Vec<String> {
    let blocks = messages.iter().flat_map(|message| &message.content);
    blocks
        .filter_map(|block| match block {
            Block::ToolUse { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct PartialCall {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct ChatMapper {
    open: Vec<PartialCall>,
    numbered: usize,
    seen_ids: Vec<String>,
    reason: Option<StopReason>,
    stopped: bool,
}

impl ChatMapper {
    fn call_piece(&mut self, piece: &Value) -> Result<(), ProviderError> {
        let index = piece["index"].as_u64();
        let id = piece["id"].as_str().unwrap_or_default();
        let name = piece["function"]["name"].as_str().unwrap_or_default();
        let at = self.open.iter().rposition(|call| index.is_none() || call.index == index).filter(|&at| {
            let call = &self.open[at];
            name.is_empty() || call.name.is_empty() || (!id.is_empty() && call.id == id)
        });
        let at = match at {
            Some(at) => at,
            None => {
                if self.open.len() >= MAX_OPEN_FUNCTION_CALLS {
                    return Err(protocol("the response opened too many function calls at once"));
                }
                self.open.push(PartialCall { index, ..PartialCall::default() });
                self.open.len() - 1
            }
        };
        let call = &mut self.open[at];
        if call.id.is_empty() {
            call.id.push_str(id);
        }
        if call.name.is_empty() {
            call.name.push_str(name);
        }
        call.arguments.push_str(piece["function"]["arguments"].as_str().unwrap_or_default());
        if call.arguments.len() > MAX_TOOL_ARGUMENT_BYTES {
            return Err(protocol("function call arguments exceeded the size limit"));
        }
        Ok(())
    }

    fn call_id(&mut self, given: String) -> String {
        let mut id = given;
        let mut number = self.numbered;
        while id.is_empty() || self.seen_ids.contains(&id) {
            id = format!("call_{number}");
            number += 1;
        }
        self.numbered += 1;
        self.seen_ids.push(id.clone());
        id
    }

    fn calls(&mut self) -> Result<Vec<TurnEvent>, ProviderError> {
        std::mem::take(&mut self.open)
            .into_iter()
            .map(|call| {
                if call.name.is_empty() {
                    return Err(protocol("a function call had no name"));
                }
                let arguments = if call.arguments.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(&call.arguments)
                        .map_err(|_| protocol("function call arguments were not valid JSON"))?
                };
                Ok(TurnEvent::ToolCall { id: self.call_id(call.id), name: call.name, arguments })
            })
            .collect()
    }

    fn finished(&mut self, reason: &str) -> Result<Vec<TurnEvent>, ProviderError> {
        let calls = match reason {
            "length" | "content_filter" => Vec::new(),
            _ => self.calls()?,
        };
        self.reason = Some(match reason {
            "length" => StopReason::MaxTokens,
            "content_filter" => StopReason::Refusal,
            _ if !calls.is_empty() => StopReason::ToolUse,
            "stop" => StopReason::EndTurn,
            _ => StopReason::Other,
        });
        Ok(calls)
    }
}

fn usage_of(usage: &Value) -> Usage {
    Usage {
        input_tokens: usage["prompt_tokens"].as_u64().unwrap_or_default(),
        output_tokens: usage["completion_tokens"].as_u64().unwrap_or_default(),
        cached_input_tokens: usage["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or_default(),
    }
}

impl EventMapper for ChatMapper {
    const ENDED_EARLY: &'static str = "the response ended before it was complete";

    fn stopped(&self) -> bool {
        self.stopped
    }

    fn map(&mut self, event: &SseEvent) -> Result<Vec<TurnEvent>, ProviderError> {
        if event.data.trim() == "[DONE]" {
            let reason = self.reason.ok_or_else(|| protocol(Self::ENDED_EARLY))?;
            self.stopped = true;
            return Ok(vec![TurnEvent::Done(reason)]);
        }
        let data: Value =
            serde_json::from_str(&event.data).map_err(|_| protocol("a stream event was not valid JSON"))?;
        if let Some(error) = data.get("error").filter(|error| !error.is_null()) {
            return Err(stream_error(error));
        }
        let mut mapped = Vec::new();
        let choice = &data["choices"][0];
        if let Some(text) = choice["delta"]["content"].as_str().filter(|text| !text.is_empty()) {
            mapped.push(TurnEvent::TextDelta(text.to_string()));
        }
        for piece in choice["delta"]["tool_calls"].as_array().into_iter().flatten() {
            self.call_piece(piece)?;
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            mapped.extend(self.finished(reason)?);
        }
        if data["usage"].is_object() {
            mapped.push(TurnEvent::Usage(usage_of(&data["usage"])));
        }
        Ok(mapped)
    }
}

#[cfg(test)]
mod tests;

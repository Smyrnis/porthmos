use async_trait::async_trait;
use reqwest::Method;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::mapping::{EventMapper, MAX_OPEN_FUNCTION_CALLS};
use crate::server::{Server, calls_so_far, fits_context, protocol, stream_error};
use crate::{
    Block, Endpoint, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, Secret,
    SseEvent, StopReason, Timeouts, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage,
};

mod lines;

use lines::LineParser;

pub struct OllamaProvider {
    server: Server,
}

impl std::fmt::Debug for OllamaProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("OllamaProvider").field("server", &self.server).finish()
    }
}

impl OllamaProvider {
    pub fn new(endpoint: Endpoint, key: Option<Secret>, timeouts: Timeouts) -> Result<Self, ProviderError> {
        Ok(Self { server: Server::new(endpoint, key, timeouts)? })
    }

    async fn entries(&self, deadline: Instant) -> Result<Vec<Value>, ProviderError> {
        let builder = self.server.request(Method::GET, "/api/tags")?;
        let mut tags = self.server.json(builder, deadline).await?;
        match tags["models"].take() {
            Value::Array(entries) => Ok(entries),
            _ => Err(protocol("the model list was not understood")),
        }
    }

    async fn show(&self, name: &str, deadline: Instant) -> Result<Value, ProviderError> {
        let builder = self
            .server
            .request(Method::POST, "/api/show")?
            .header(CONTENT_TYPE, "application/json")
            .body(json!({"model": name}).to_string());
        self.server.json(builder, deadline).await
    }

    fn info(&self, name: &str, entry: &Value, shown: &Value) -> ModelInfo {
        let capabilities = shown["capabilities"].as_array();
        let maximum = shown["model_info"].as_object().and_then(|info| {
            info.iter().find(|(key, _)| key.ends_with(".context_length")).and_then(|(_, value)| value.as_u64())
        });
        let window = self.server.endpoint().context_window;
        ModelInfo {
            id: name.to_string(),
            display_name: None,
            context: maximum.map(|maximum| maximum.min(window)),
            tools: capabilities.map(|all| all.iter().any(|capability| capability == "tools")),
            remote: is_remote(name, entry) || is_remote(name, shown),
        }
    }
}

fn entry_name(entry: &Value) -> Option<&str> {
    entry["name"].as_str().or_else(|| entry["model"].as_str())
}

fn tagged(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    if last.contains(':') { name.to_string() } else { format!("{name}:latest") }
}

fn is_remote(name: &str, facts: &Value) -> bool {
    let named = |field: &str| facts[field].as_str().is_some_and(|text| !text.is_empty());
    named("remote_host") || named("remote_model") || tagged(name).ends_with("cloud")
}

fn embeds_only(shown: &Value) -> bool {
    shown["capabilities"].as_array().is_some_and(|all| !all.iter().any(|capability| capability == "completion"))
}

#[async_trait]
impl Provider for OllamaProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Ollama
    }

    fn locality(&self) -> Locality {
        self.server.endpoint().locality()
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let body = request_body(&request, self.server.endpoint().context_window).to_string();
        fits_context(&body, request.max_output_tokens, self.server.endpoint().context_window)?;
        let builder =
            self.server.request(Method::POST, "/api/chat")?.header(CONTENT_TYPE, "application/json").body(body);
        let mapper = ChatMapper { numbered: calls_so_far(&request.messages), ..ChatMapper::default() };
        self.server.stream(builder, LineParser::default(), mapper).await
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let deadline = self.server.deadline();
        let mut listed = Vec::new();
        for entry in self.entries(deadline).await? {
            let name = entry_name(&entry).ok_or_else(|| protocol("the model list was not understood"))?;
            let shown = self.show(name, deadline).await.unwrap_or(Value::Null);
            if !embeds_only(&shown) {
                listed.push(self.info(name, &entry, &shown));
            }
        }
        Ok(listed)
    }

    async fn model(&self, id: &str) -> Result<ModelInfo, ProviderError> {
        let deadline = self.server.deadline();
        let wanted = tagged(id);
        let entries = self.entries(deadline).await?;
        let entry = entries
            .iter()
            .find(|entry| entry_name(entry).is_some_and(|name| tagged(name) == wanted))
            .ok_or_else(|| {
                let message = format!("the server does not list the model {id}");
                ProviderError::new(ErrorKind::InvalidRequest, None, message)
            })?;
        let shown = self.show(id, deadline).await?;
        Ok(self.info(id, entry, &shown))
    }
}

fn tool_names(messages: &[Message]) -> Vec<(&str, &str)> {
    messages
        .iter()
        .flat_map(|message| &message.content)
        .filter_map(|block| match block {
            Block::ToolUse { id, name, .. } => Some((id.as_str(), name.as_str())),
            _ => None,
        })
        .collect()
}

fn message_items(message: &Message, names: &[(&str, &str)]) -> Vec<Value> {
    let mut items = Vec::new();
    let mut text = String::new();
    let mut calls = Vec::new();
    for block in &message.content {
        match block {
            Block::Text(part) => text.push_str(part),
            Block::ToolUse { name, arguments, .. } => {
                calls.push(json!({"type": "function", "function": {"name": name, "arguments": arguments}}));
            }
            Block::ToolResult { id, text, .. } => {
                let name = names.iter().rfind(|(call, _)| call == id).map_or("", |(_, name)| name);
                items.push(json!({"role": "tool", "tool_name": name, "content": text}));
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

fn request_body(request: &TurnRequest, context_window: u64) -> Value {
    let names = tool_names(&request.messages);
    let system = (!request.system.is_empty()).then(|| json!({"role": "system", "content": request.system}));
    let history = request.messages.iter().flat_map(|message| message_items(message, &names));
    let mut body = json!({
        "model": request.model,
        "messages": system.into_iter().chain(history).collect::<Vec<_>>(),
        "stream": true,
        "truncate": false,
        "shift": false,
        "options": {"num_ctx": context_window, "num_predict": request.max_output_tokens},
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(tool_json).collect::<Vec<_>>());
    }
    body
}

#[derive(Default)]
struct ChatMapper {
    calls: Vec<(String, Value)>,
    numbered: usize,
    stopped: bool,
}

impl ChatMapper {
    fn call(&mut self, call: &Value) -> Result<(), ProviderError> {
        if self.calls.len() >= MAX_OPEN_FUNCTION_CALLS {
            return Err(protocol("the response opened too many function calls at once"));
        }
        let function = &call["function"];
        let name = function["name"].as_str().filter(|name| !name.is_empty());
        let name = name.ok_or_else(|| protocol("a function call had no name"))?;
        let arguments = match &function["arguments"] {
            Value::Null => json!({}),
            Value::String(text) => {
                serde_json::from_str(text).map_err(|_| protocol("function call arguments were not valid JSON"))?
            }
            arguments => arguments.clone(),
        };
        self.calls.push((name.to_string(), arguments));
        Ok(())
    }

    fn done(&mut self, data: &Value) -> Vec<TurnEvent> {
        let cut = data["done_reason"] == "length";
        let calls = std::mem::take(&mut self.calls);
        let reason = match data["done_reason"].as_str() {
            Some("length") => StopReason::MaxTokens,
            _ if !calls.is_empty() => StopReason::ToolUse,
            Some("stop") | None => StopReason::EndTurn,
            Some(_) => StopReason::Other,
        };
        let numbered = self.numbered;
        let calls = calls.into_iter().filter(|_| !cut).enumerate().map(|(at, (name, arguments))| TurnEvent::ToolCall {
            id: format!("call_{}", numbered + at),
            name,
            arguments,
        });
        let usage = Usage {
            input_tokens: data["prompt_eval_count"].as_u64().unwrap_or_default(),
            output_tokens: data["eval_count"].as_u64().unwrap_or_default(),
            cached_input_tokens: 0,
        };
        self.stopped = true;
        calls.chain([TurnEvent::Usage(usage), TurnEvent::Done(reason)]).collect()
    }
}

impl EventMapper for ChatMapper {
    const ENDED_EARLY: &'static str = "the response ended before it was complete";

    fn stopped(&self) -> bool {
        self.stopped
    }

    fn map(&mut self, event: &SseEvent) -> Result<Vec<TurnEvent>, ProviderError> {
        let data: Value =
            serde_json::from_str(&event.data).map_err(|_| protocol("a stream line was not valid JSON"))?;
        if let Some(error) = data.get("error").filter(|error| !error.is_null()) {
            return Err(stream_error(error));
        }
        let message = &data["message"];
        let mut mapped = Vec::new();
        if let Some(text) = message["content"].as_str().filter(|text| !text.is_empty()) {
            mapped.push(TurnEvent::TextDelta(text.to_string()));
        }
        for call in message["tool_calls"].as_array().into_iter().flatten() {
            self.call(call)?;
        }
        if data["done"] == true {
            mapped.extend(self.done(&data));
        }
        Ok(mapped)
    }
}

#[cfg(test)]
mod tests;

use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};

use super::*;
use crate::testing::server::{Canned, FixtureServer};
use crate::{Address, Role, Usage};

type Outcome = Vec<Result<TurnEvent, ProviderError>>;

fn reply(status: u16, body: String, chunk: usize) -> Canned {
    let chunks = body.into_bytes().chunks(chunk).map(|chunk| (chunk.to_vec(), Duration::ZERO)).collect();
    Canned { status, chunks, ..Canned::default() }
}

fn lines(values: &[Value]) -> Canned {
    reply(200, values.iter().map(|value| format!("{value}\n")).collect(), 7)
}

fn json_reply(value: Value) -> Canned {
    reply(200, value.to_string(), 1024)
}

fn said(content: &str) -> Value {
    json!({"message": {"role": "assistant", "content": content}, "done": false})
}

fn calling(paths: &[&str]) -> Value {
    let calls: Vec<Value> =
        paths.iter().map(|path| json!({"function": {"name": "read_file", "arguments": {"path": path}}})).collect();
    json!({"message": {"role": "assistant", "content": "", "tool_calls": calls}, "done": false})
}

fn done(reason: &str) -> Value {
    json!({"message": {"role": "assistant", "content": ""}, "done": true, "done_reason": reason,
        "prompt_eval_count": 11, "eval_count": 4})
}

fn provider(address: &str, context_window: u64) -> OllamaProvider {
    let endpoint = Endpoint { address: Address::parse(address).unwrap(), runs_here: true, context_window };
    OllamaProvider::new(endpoint, None, Timeouts::default()).unwrap()
}

fn request(messages: Vec<Message>) -> TurnRequest {
    TurnRequest {
        model: "qwen3:8b".to_string(),
        system: "be brief".to_string(),
        messages,
        tools: vec![ToolDef { name: "read_file".to_string(), description: "reads".to_string(), schema: json!({}) }],
        max_output_tokens: 4096,
    }
}

async fn run(responses: Vec<Canned>, request: TurnRequest) -> (Outcome, FixtureServer) {
    let server = FixtureServer::start(responses);
    let outcome = match provider(&server.base_url(), 16_384).turn(request).await {
        Ok(stream) => stream.collect().await,
        Err(error) => vec![Err(error)],
    };
    (outcome, server)
}

fn hello() -> TurnRequest {
    request(vec![Message::user_text("hi")])
}

fn body(server: &FixtureServer, at: usize) -> Value {
    serde_json::from_slice(&server.requests()[at].body).unwrap()
}

fn failure(outcome: &Outcome) -> ProviderError {
    match outcome.last() {
        Some(Err(error)) => error.clone(),
        other => panic!("expected a failure, got {other:?}"),
    }
}

fn ids(outcome: &Outcome) -> Vec<String> {
    outcome
        .iter()
        .filter_map(|item| match item {
            Ok(TurnEvent::ToolCall { id, .. }) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn lines_split_across_chunks_are_read() {
    let (outcome, server) = run(vec![lines(&[said("Καλη"), said("μέρα"), done("stop")])], hello()).await;

    assert_eq!(
        outcome,
        vec![
            Ok(TurnEvent::TextDelta("Καλη".to_string())),
            Ok(TurnEvent::TextDelta("μέρα".to_string())),
            Ok(TurnEvent::Usage(Usage { input_tokens: 11, output_tokens: 4, cached_input_tokens: 0 })),
            Ok(TurnEvent::Done(StopReason::EndTurn)),
        ]
    );
    assert_eq!(server.requests()[0].path, "/api/chat");
    let sent = body(&server, 0);
    assert_eq!(sent["model"], "qwen3:8b");
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["options"], json!({"num_ctx": 16_384, "num_predict": 4096}));
    assert_eq!(sent["truncate"], false);
    assert_eq!(sent["shift"], false);
    assert_eq!(sent["tools"][0]["function"]["name"], "read_file");
}

#[tokio::test]
async fn calls_without_ids_get_distinct_ones() {
    let earlier = Message {
        role: Role::Assistant,
        content: vec![Block::ToolUse {
            id: "call_0".to_string(),
            name: "list_directory".to_string(),
            arguments: json!({"path": "/"}),
        }],
    };
    let result = Message {
        role: Role::User,
        content: vec![Block::ToolResult { id: "call_0".to_string(), text: "bin".to_string(), is_error: false }],
    };

    let (outcome, server) =
        run(vec![lines(&[calling(&["/a", "/b"]), calling(&["/c"]), done("stop")])], request(vec![earlier, result]))
            .await;

    assert_eq!(ids(&outcome), ["call_1", "call_2", "call_3"]);
    assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::ToolUse))));
    assert_eq!(
        body(&server, 0)["messages"],
        json!([
            {"role": "system", "content": "be brief"},
            {"role": "assistant", "content": "", "tool_calls": [
                {"type": "function", "function": {"name": "list_directory", "arguments": {"path": "/"}}}]},
            {"role": "tool", "tool_name": "list_directory", "content": "bin"},
        ])
    );
}

#[tokio::test]
async fn errors_and_early_ends_are_failures() {
    let full = json!({"error": "input length exceeds maximum context length"});
    let (outcome, _) = run(vec![reply(400, full.to_string(), 64)], hello()).await;
    assert_eq!(failure(&outcome).kind, ErrorKind::ContextTooLong);

    let (outcome, _) = run(vec![reply(404, json!({"error": "model not found"}).to_string(), 64)], hello()).await;
    assert!(failure(&outcome).message.contains("model not found"));

    let (outcome, _) = run(vec![lines(&[said("a"), full])], hello()).await;
    assert_eq!(failure(&outcome).kind, ErrorKind::ContextTooLong);

    let (outcome, _) = run(vec![lines(&[said("half")])], hello()).await;
    assert_eq!(failure(&outcome).kind, ErrorKind::Protocol);

    let (outcome, _) = run(vec![lines(&[calling(&["/a"]), done("length")])], hello()).await;
    assert!(ids(&outcome).is_empty());
    assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::MaxTokens))));
}

#[tokio::test]
async fn a_line_over_the_byte_limit_ends_the_turn() {
    let (outcome, _) = run(vec![reply(200, "x".repeat(1024 * 1024 + 2), 64 * 1024)], hello()).await;

    assert_eq!(failure(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn an_oversized_request_is_not_sent() {
    let long = request(vec![Message::user_text(&"a".repeat((16_384 - 4096) * 3))]);

    let (outcome, server) = run(vec![lines(&[done("stop")])], long).await;

    assert_eq!(failure(&outcome).kind, ErrorKind::ContextTooLong);
    assert!(server.requests().is_empty());
}

fn tags(names: &[&str]) -> Canned {
    let models: Vec<Value> = names.iter().map(|name| json!({"name": name, "model": name})).collect();
    json_reply(json!({"models": models}))
}

fn show(capabilities: &[&str], context: u64) -> Canned {
    json_reply(json!({"capabilities": capabilities,
        "model_info": {"general.architecture": "qwen3", "qwen3.context_length": context}}))
}

#[tokio::test]
async fn tools_and_context_come_from_show() {
    let server = FixtureServer::start(vec![
        tags(&["small:1b", "big:70b"]),
        show(&["completion"], 4096),
        show(&["completion", "tools"], 131_072),
    ]);

    let listed = provider(&server.base_url(), 32_768).models().await.unwrap();

    let facts: Vec<_> =
        listed.iter().map(|model| (model.id.as_str(), model.context, model.tools, model.remote)).collect();
    assert_eq!(facts, [("small:1b", Some(4096), Some(false), false), ("big:70b", Some(32_768), Some(true), false)]);
    assert_eq!(server.requests()[0].path, "/api/tags");
    assert_eq!(server.requests()[1].path, "/api/show");
    assert_eq!(body(&server, 1), json!({"model": "small:1b"}));
}

#[tokio::test]
async fn num_ctx_is_the_setting_capped_by_the_model() {
    for (setting, maximum, expected) in [(32_768, 8192, 8192), (8192, 131_072, 8192)] {
        let server = FixtureServer::start(vec![tags(&["qwen3:latest"]), show(&["completion", "tools"], maximum)]);

        let model = provider(&server.base_url(), setting).model("qwen3").await.unwrap();

        assert_eq!((model.id.as_str(), model.context), ("qwen3", Some(expected)));
    }
}

#[tokio::test]
async fn a_remote_entry_or_cloud_tag_is_marked_remote() {
    let entries = json!({"models": [
        {"name": "proxied:latest", "remote_host": "https://ollama.com"},
        {"name": "renamed:latest", "remote_model": "gpt-oss:120b"},
        {"name": "gpt-oss:120b-cloud"},
        {"name": "glm:cloud"},
        {"name": "cloudy:7b", "remote_host": ""},
    ]});
    let mut replies = vec![json_reply(entries)];
    replies.extend((0..5).map(|_| show(&["completion"], 8192)));
    let server = FixtureServer::start(replies);

    let listed = provider(&server.base_url(), 16_384).models().await.unwrap();

    let remote: Vec<bool> = listed.iter().map(|model| model.remote).collect();
    assert_eq!(remote, [true, true, true, true, false]);

    let server = FixtureServer::start(vec![
        tags(&["quiet:latest"]),
        json_reply(json!({"capabilities": ["completion"], "remote_host": "https://ollama.com"})),
    ]);
    assert!(provider(&server.base_url(), 16_384).model("quiet").await.unwrap().remote);
}

#[tokio::test]
async fn models_without_completion_are_left_out() {
    let server = FixtureServer::start(vec![
        tags(&["embed:latest", "old:latest", "broken:latest"]),
        show(&["embedding"], 512),
        json_reply(json!({})),
        reply(500, "{}".to_string(), 64),
    ]);

    let listed = provider(&server.base_url(), 16_384).models().await.unwrap();

    let facts: Vec<_> = listed.iter().map(|model| (model.id.as_str(), model.tools)).collect();
    assert_eq!(facts, [("old:latest", None), ("broken:latest", None)]);
}

#[tokio::test]
async fn a_failed_lookup_is_an_error_not_a_local_model() {
    for replies in [
        vec![reply(500, "{}".to_string(), 64)],
        vec![tags(&["other:latest"]), show(&["completion"], 8192)],
        vec![tags(&["wanted:latest"]), reply(500, "{}".to_string(), 64)],
        vec![reply(200, "not json".to_string(), 64)],
    ] {
        let server = FixtureServer::start(replies);

        assert!(provider(&server.base_url(), 16_384).model("wanted").await.is_err());
    }
    assert!(provider("http://127.0.0.1:1", 16_384).model("wanted").await.is_err());
}

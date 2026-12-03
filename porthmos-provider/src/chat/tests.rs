use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};

use super::*;
use crate::testing::server::{Canned, FixtureServer};
use crate::{Address, ErrorKind, Usage};

type Outcome = Vec<Result<TurnEvent, ProviderError>>;

fn test_key() -> String {
    ["sk-", "local-", "Vb7Qm2Xe9Tr4", "-fixture"].concat()
}

fn reply(status: u16, body: String) -> Canned {
    let size = if body.len() > 4096 { 64 * 1024 } else { 17 };
    let chunks = body.into_bytes().chunks(size).map(|chunk| (chunk.to_vec(), Duration::ZERO)).collect();
    Canned { status, chunks, ..Canned::default() }
}

fn lines(chunks: &[Value]) -> String {
    chunks.iter().map(|chunk| format!("data: {chunk}\n\n")).collect()
}

fn sse(chunks: &[Value]) -> Canned {
    reply(200, format!("{}data: [DONE]\n\n", lines(chunks)))
}

fn delta(delta: Value) -> Value {
    json!({"choices": [{"index": 0, "delta": delta, "finish_reason": null}]})
}

fn finish(reason: &str) -> Value {
    json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]})
}

fn usage_chunk() -> Value {
    json!({"choices": [], "usage": {"prompt_tokens": 12, "completion_tokens": 5,
        "prompt_tokens_details": {"cached_tokens": 3}}})
}

fn endpoint(address: &str, runs_here: bool, context_window: u64) -> Endpoint {
    Endpoint { address: Address::parse(address).unwrap(), runs_here, context_window }
}

fn provider(kind: ProviderKind, address: &str, key: Option<String>) -> ChatProvider {
    ChatProvider::new(kind, endpoint(address, false, 16_384), key.map(Secret::new), Timeouts::default()).unwrap()
}

fn request(messages: Vec<Message>) -> TurnRequest {
    TurnRequest {
        model: "qwen".to_string(),
        system: "be brief".to_string(),
        messages,
        tools: vec![ToolDef { name: "read_file".to_string(), description: "reads".to_string(), schema: json!({}) }],
        max_output_tokens: 4096,
    }
}

fn hello() -> TurnRequest {
    request(vec![Message::user_text("hi")])
}

async fn outcome_of(provider: &ChatProvider, request: TurnRequest) -> Outcome {
    match provider.turn(request).await {
        Ok(stream) => stream.collect().await,
        Err(error) => vec![Err(error)],
    }
}

async fn run(response: Canned, request: TurnRequest) -> (Outcome, FixtureServer) {
    let server = FixtureServer::start(vec![response]);
    let outcome = outcome_of(&provider(ProviderKind::LmStudio, &server.base_url(), None), request).await;
    (outcome, server)
}

fn calls(outcome: &Outcome) -> Vec<(String, String, Value)> {
    outcome
        .iter()
        .filter_map(|item| match item {
            Ok(TurnEvent::ToolCall { id, name, arguments }) => Some((id.clone(), name.clone(), arguments.clone())),
            _ => None,
        })
        .collect()
}

fn call(id: &str, path: &str) -> (String, String, Value) {
    (id.to_string(), "read_file".to_string(), json!({"path": path}))
}

fn body(server: &FixtureServer) -> Value {
    serde_json::from_slice(&server.requests()[0].body).unwrap()
}

fn failure(outcome: &Outcome) -> ProviderError {
    match outcome.last() {
        Some(Err(error)) => error.clone(),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test]
async fn text_and_usage_stream_through() {
    let chunks = [
        delta(json!({"role": "assistant", "content": "Hel"})),
        delta(json!({"content": "lo"})),
        finish("stop"),
        usage_chunk(),
    ];

    let (outcome, server) = run(sse(&chunks), hello()).await;

    assert_eq!(
        outcome,
        vec![
            Ok(TurnEvent::TextDelta("Hel".to_string())),
            Ok(TurnEvent::TextDelta("lo".to_string())),
            Ok(TurnEvent::Usage(Usage { input_tokens: 12, output_tokens: 5, cached_input_tokens: 3 })),
            Ok(TurnEvent::Done(StopReason::EndTurn)),
        ]
    );
    assert_eq!(server.requests()[0].path, "/v1/chat/completions");
    let sent = body(&server);
    assert_eq!(sent["model"], "qwen");
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["stream_options"], json!({"include_usage": true}));
    assert_eq!(sent["max_tokens"], 4096);
    assert_eq!(sent["messages"], json!([{"role": "system", "content": "be brief"}, {"role": "user", "content": "hi"}]));
    assert_eq!(sent["tools"][0]["function"]["name"], "read_file");
}

#[tokio::test]
async fn a_compatible_address_already_names_the_version() {
    let server = FixtureServer::start(vec![sse(&[finish("stop")])]);
    let address = format!("{}/openai/v1", server.base_url());

    outcome_of(&provider(ProviderKind::Compatible, &address, None), hello()).await;

    assert_eq!(server.requests()[0].path, "/openai/v1/chat/completions");
}

#[tokio::test]
async fn a_tool_call_in_pieces_is_assembled() {
    let piece = |arguments: &str| delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": arguments}}]}));
    let chunks = [
        delta(json!({"tool_calls": [{"index": 0, "id": "abc", "type": "function",
            "function": {"name": "read_file", "arguments": ""}}]})),
        piece("{\"path\":"),
        piece("\"/a\"}"),
        finish("tool_calls"),
    ];

    let (outcome, _) = run(sse(&chunks), hello()).await;

    assert_eq!(calls(&outcome), [call("abc", "/a")]);
    assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::ToolUse))));
}

#[tokio::test]
async fn two_calls_keep_their_own_arguments() {
    let whole = |index: Option<u64>, path: &str| {
        let mut call = json!({"function": {"name": "read_file", "arguments": json!({"path": path}).to_string()}});
        if let Some(index) = index {
            call["index"] = json!(index);
        }
        call
    };
    let earlier = Message {
        role: Role::Assistant,
        content: vec![Block::ToolUse { id: "call_0".to_string(), name: "read_file".to_string(), arguments: json!({}) }],
    };

    for index in [None, Some(0)] {
        let chunks = [delta(json!({"tool_calls": [whole(index, "/a"), whole(index, "/b")]})), finish("stop")];
        let (outcome, _) = run(sse(&chunks), request(vec![earlier.clone()])).await;
        assert_eq!(calls(&outcome), [call("call_1", "/a"), call("call_2", "/b")], "{index:?}");
        assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::ToolUse))));
    }

    let split = [
        delta(
            json!({"tool_calls": [{"index": 0, "id": "x", "function": {"name": "read_file", "arguments": "{\"path\""}},
            {"index": 1, "id": "x", "function": {"name": "read_file", "arguments": "{\"path\""}}]}),
        ),
        delta(json!({"tool_calls": [{"index": 1, "function": {"arguments": ":\"/b\"}"}}]})),
        delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": ":\"/a\"}"}}]})),
        finish("tool_calls"),
    ];
    let (outcome, _) = run(sse(&split), hello()).await;
    assert_eq!(calls(&outcome), [call("x", "/a"), call("call_1", "/b")]);
}

#[tokio::test]
async fn tool_results_go_back_with_their_call_ids() {
    let asked = Message {
        role: Role::Assistant,
        content: vec![
            Block::Text("reading".to_string()),
            Block::ToolUse { id: "c1".to_string(), name: "read_file".to_string(), arguments: json!({"path": "/a"}) },
            Block::Opaque { provider: ProviderKind::Anthropic, json: json!({"type": "thinking"}) },
        ],
    };
    let answered = Message {
        role: Role::User,
        content: vec![Block::ToolResult { id: "c1".to_string(), text: "contents".to_string(), is_error: false }],
    };

    let (_, server) = run(sse(&[finish("stop")]), request(vec![asked, answered])).await;

    assert_eq!(
        body(&server)["messages"],
        json!([
            {"role": "system", "content": "be brief"},
            {"role": "assistant", "content": "reading", "tool_calls": [{"id": "c1", "type": "function",
                "function": {"name": "read_file", "arguments": "{\"path\":\"/a\"}"}}]},
            {"role": "tool", "tool_call_id": "c1", "content": "contents"},
        ])
    );
}

#[tokio::test]
async fn no_key_means_no_authorization_header() {
    for (key, expected) in [(None, None), (Some(String::new()), None), (Some(test_key()), Some(test_key()))] {
        let server = FixtureServer::start(vec![sse(&[finish("stop")])]);

        outcome_of(&provider(ProviderKind::LlamaCpp, &server.base_url(), key), hello()).await;

        let expected = expected.map(|key| format!("Bearer {key}"));
        assert_eq!(server.requests()[0].header("authorization"), expected.as_deref());
    }
}

#[tokio::test]
async fn an_error_body_never_carries_the_key() {
    let echo = json!({"error": {"message": format!("bad key {}", test_key())}}).to_string();
    let streamed = lines(&[json!({"error": {"message": format!("lost {}", test_key())}})]);
    for response in [reply(401, echo), reply(200, streamed)] {
        let server = FixtureServer::start(vec![response]);
        let provider = provider(ProviderKind::Compatible, &server.base_url(), Some(test_key()));

        let error = failure(&outcome_of(&provider, hello()).await);

        assert!(!error.to_string().contains(&test_key()[..12]), "{error}");
        assert!(!format!("{error:?} {provider:?}").contains(&test_key()[..12]));
    }
}

#[tokio::test]
async fn a_stream_that_ends_early_is_an_error() {
    for body in [lines(&[delta(json!({"content": "half"}))]), "data: [DONE]\n\n".to_string()] {
        let (outcome, _) = run(reply(200, body), hello()).await;
        assert_eq!(failure(&outcome).kind, ErrorKind::Protocol);
    }
}

#[tokio::test]
async fn a_call_cut_off_by_the_length_limit_is_not_run() {
    let chunks = [
        delta(
            json!({"tool_calls": [{"index": 0, "id": "a", "function": {"name": "read_file", "arguments": "{\"pa"}}]}),
        ),
        finish("length"),
    ];

    let (outcome, _) = run(sse(&chunks), hello()).await;

    assert!(calls(&outcome).is_empty());
    assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::MaxTokens))));
}

#[tokio::test]
async fn arguments_over_the_limit_or_not_json_end_the_turn() {
    let call = |arguments: String| {
        delta(
            json!({"tool_calls": [{"index": 0, "id": "a", "function": {"name": "read_file", "arguments": arguments}}]}),
        )
    };
    for chunks in [vec![call("x".repeat(600 * 1024)), call("x".repeat(600 * 1024))], vec![call("{".to_string())]] {
        let mut chunks = chunks;
        chunks.push(finish("tool_calls"));
        let (outcome, _) = run(sse(&chunks), hello()).await;
        assert_eq!(failure(&outcome).kind, ErrorKind::Protocol);
        assert!(calls(&outcome).is_empty());
    }
}

#[tokio::test]
async fn an_oversized_request_is_not_sent() {
    let server = FixtureServer::start(vec![sse(&[finish("stop")])]);
    let provider = provider(ProviderKind::LmStudio, &server.base_url(), None);
    let long = request(vec![Message::user_text(&"a".repeat((16_384 - 4096) * 3))]);

    let error = failure(&outcome_of(&provider, long).await);

    assert_eq!(error.kind, ErrorKind::ContextTooLong);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_full_context_reported_by_the_server_is_named() {
    let body = json!({"error": {"code": 400, "type": "exceed_context_size_error",
        "message": "the request exceeds the available context size. try increasing it"}});

    let (outcome, _) = run(reply(400, body.to_string()), hello()).await;

    assert_eq!(failure(&outcome).kind, ErrorKind::ContextTooLong);
}

#[test]
fn locality_needs_both_this_computer_and_the_tick() {
    let locality = |address: &str, runs_here| {
        let endpoint = endpoint(address, runs_here, 16_384);
        ChatProvider::new(ProviderKind::Compatible, endpoint, None, Timeouts::default()).unwrap().locality()
    };

    assert_eq!(locality("http://localhost:1234", true), Locality::Local);
    assert_eq!(locality("http://localhost:1234", false), Locality::Cloud);
    assert_eq!(locality("https://llm.example/v1", true), Locality::Cloud);
}

fn listing(value: Value) -> Canned {
    reply(200, value.to_string())
}

async fn listed(kind: ProviderKind, responses: Vec<Canned>) -> (Vec<ModelInfo>, FixtureServer) {
    let server = FixtureServer::start(responses);
    let listed = provider(kind, &server.base_url(), None).models().await.unwrap();
    (listed, server)
}

fn facts(models: &[ModelInfo]) -> Vec<(&str, Option<u64>, Option<bool>)> {
    models.iter().map(|model| (model.id.as_str(), model.context, model.tools)).collect()
}

fn studio(models: Value) -> Canned {
    listing(json!({"models": models}))
}

#[tokio::test]
async fn lm_studio_prefers_the_loaded_size() {
    let models = json!([
        {"type": "llm", "key": "loaded", "display_name": "Loaded", "max_context_length": 131_072,
            "loaded_instances": [{"id": "loaded", "config": {"context_length": 8192}}],
            "capabilities": {"trained_for_tool_use": true}},
        {"type": "llm", "key": "small", "max_context_length": 4096, "loaded_instances": [],
            "capabilities": {"trained_for_tool_use": false}},
        {"type": "llm", "key": "large", "max_context_length": 131_072, "loaded_instances": []},
    ]);

    let (listed, server) = listed(ProviderKind::LmStudio, vec![studio(models)]).await;

    assert_eq!(
        facts(&listed),
        [("loaded", Some(8192), Some(true)), ("small", Some(4096), Some(false)), ("large", Some(16_384), None)]
    );
    assert_eq!(listed[0].display_name.as_deref(), Some("Loaded"));
    assert_eq!(server.requests()[0].path, "/api/v1/models");
}

#[tokio::test]
async fn lm_studio_leaves_out_embedding_models() {
    let models = json!([{"type": "embedding", "key": "embed"}, {"type": "llm", "key": "chat"}]);

    let (listed, _) = listed(ProviderKind::LmStudio, vec![studio(models)]).await;

    assert_eq!(facts(&listed), [("chat", None, None)]);
}

#[tokio::test]
async fn llama_cpp_reads_the_context_from_props() {
    let models = listing(json!({"data": [{"id": "gguf"}]}));
    let props = listing(json!({"default_generation_settings": {"n_ctx": 4096}}));

    let (listed, server) = listed(ProviderKind::LlamaCpp, vec![models, props]).await;

    assert_eq!(facts(&listed), [("gguf", Some(4096), None)]);
    let paths: Vec<String> = server.requests().iter().map(|request| request.path.clone()).collect();
    assert_eq!(paths, ["/v1/models", "/props"]);

    let server = FixtureServer::start(vec![listing(json!({"data": [{"id": "gguf"}]})), reply(404, "{}".to_string())]);
    assert!(provider(ProviderKind::LlamaCpp, &server.base_url(), None).models().await.is_err());
}

#[tokio::test]
async fn compatible_models_take_the_configured_size() {
    let models = listing(json!({"data": [{"id": "one"}, {"id": "two"}]}));

    let (listed, server) = listed(ProviderKind::Compatible, vec![models]).await;

    assert_eq!(facts(&listed), [("one", Some(16_384), None), ("two", Some(16_384), None)]);
    assert_eq!(server.requests()[0].path, "/models");
}

#[tokio::test]
async fn a_server_that_is_not_running_fails_at_once() {
    for kind in [ProviderKind::LmStudio, ProviderKind::LlamaCpp, ProviderKind::Compatible] {
        let provider = provider(kind, "http://127.0.0.1:1", None);

        let error = tokio::time::timeout(Duration::from_secs(5), provider.models()).await.unwrap().unwrap_err();

        assert_eq!(error.kind, ErrorKind::Network, "{kind:?}");
    }
}

#[tokio::test]
async fn a_turn_that_never_stops_growing_is_cut() {
    let piece = "x".repeat(64 * 1024);
    let chunks = vec![delta(json!({"content": piece})); 140];

    let (outcome, _) = run(sse(&chunks), hello()).await;

    assert_eq!(failure(&outcome).kind, ErrorKind::Protocol);
    let kept: usize = outcome
        .iter()
        .filter_map(|item| match item {
            Ok(TurnEvent::TextDelta(text)) => Some(text.len()),
            _ => None,
        })
        .sum();
    assert!(kept <= 8 * 1024 * 1024, "{kept}");
}

#[tokio::test]
async fn an_id_used_in_an_earlier_turn_is_replaced() {
    let earlier = Message {
        role: Role::Assistant,
        content: vec![Block::ToolUse { id: "x".to_string(), name: "read_file".to_string(), arguments: json!({}) }],
    };
    let chunks = [
        delta(json!({"tool_calls": [{"index": 0, "id": "x",
            "function": {"name": "read_file", "arguments": "{\"path\":\"/a\"}"}}]})),
        finish("tool_calls"),
    ];

    let (outcome, _) = run(sse(&chunks), request(vec![earlier])).await;

    assert_eq!(calls(&outcome), [call("call_1", "/a")]);
}

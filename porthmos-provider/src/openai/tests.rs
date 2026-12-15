use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::*;
use crate::secret::REDACTED;
use crate::testing::server::{Canned, FixtureServer, RecordedRequest};
use crate::{Block, Message, Role, Secret, StaticKey, StopReason, ToolDef, TurnEvent, Usage};

type Outcome = Vec<Result<TurnEvent, ProviderError>>;

const TOKEN_MIDDLE: &str = "Rt3Nc5Kp";

fn test_token() -> String {
    ["sk-", "proj-", "Hq8YwRt3", "Nc5KpLs1", "-fixture"].concat()
}

fn rotated_token(turn: usize) -> String {
    format!("{}-{turn}", test_token())
}

fn fixture(name: &str) -> &'static str {
    match name {
        "text" => include_str!("fixtures/text.sse"),
        "function_call" => include_str!("fixtures/function_call.sse"),
        "parallel_calls" => include_str!("fixtures/parallel_calls.sse"),
        "reasoning" => include_str!("fixtures/reasoning.sse"),
        "invalid_arguments" => include_str!("fixtures/invalid_arguments.sse"),
        "failed_mid_stream" => include_str!("fixtures/failed_mid_stream.sse"),
        "cut_before_completed" => include_str!("fixtures/cut_before_completed.sse"),
        "cached_usage" => include_str!("fixtures/cached_usage.sse"),
        "incomplete" => include_str!("fixtures/incomplete.sse"),
        _ => panic!("unknown fixture {name}"),
    }
}

fn chunked(body: &str, chunk_size: usize) -> Vec<(Vec<u8>, Duration)> {
    body.as_bytes().chunks(chunk_size).map(|chunk| (chunk.to_vec(), Duration::ZERO)).collect()
}

fn canned(status: u16, content_type: &str, body: &str, chunk_size: usize) -> Canned {
    Canned {
        status,
        headers: vec![("content-type".to_string(), content_type.to_string())],
        chunks: chunked(body, chunk_size),
        hang_after: false,
    }
}

fn sse(body: &str) -> Canned {
    canned(200, "text/event-stream", body, 64)
}

fn json_body(status: u16, body: &str) -> Canned {
    canned(status, "application/json", body, 1024)
}

fn static_tokens() -> Arc<dyn TokenSource> {
    Arc::new(StaticKey::new(Secret::new(test_token())))
}

fn provider_for(base_url: String) -> OpenAiProvider {
    OpenAiProvider::new(static_tokens(), Some(base_url), Timeouts::default()).unwrap()
}

fn request() -> TurnRequest {
    TurnRequest {
        model: "gpt-test".to_string(),
        system: "be brief".to_string(),
        messages: vec![Message::user_text("hi")],
        tools: Vec::new(),
        max_output_tokens: 1024,
    }
}

async fn outcome_of(provider: &OpenAiProvider, request: TurnRequest) -> Outcome {
    match provider.turn(request).await {
        Ok(stream) => stream.collect().await,
        Err(error) => vec![Err(error)],
    }
}

async fn run(responses: Vec<Canned>) -> (Outcome, FixtureServer) {
    let server = FixtureServer::start(responses);
    let outcome = outcome_of(&provider_for(server.base_url()), request()).await;
    (outcome, server)
}

async fn run_fixture(name: &str) -> Outcome {
    run(vec![sse(fixture(name))]).await.0
}

fn last_error(outcome: &Outcome) -> ProviderError {
    match outcome.last() {
        Some(Err(error)) => error.clone(),
        other => panic!("expected the outcome to end with an error, got {other:?}"),
    }
}

fn body_json(recorded: &RecordedRequest) -> Value {
    serde_json::from_slice(&recorded.body).unwrap()
}

fn usage(input_tokens: u64, output_tokens: u64, cached_input_tokens: u64) -> TurnEvent {
    TurnEvent::Usage(Usage { input_tokens, output_tokens, cached_input_tokens })
}

fn text(delta: &str) -> TurnEvent {
    TurnEvent::TextDelta(delta.to_string())
}

fn tool_call(id: &str, name: &str, arguments: Value) -> TurnEvent {
    TurnEvent::ToolCall { id: id.to_string(), name: name.to_string(), arguments }
}

fn call_item(call_id: &str, name: &str, arguments: &str) -> Value {
    json!({"id": format!("fc_{call_id}"), "type": "function_call", "status": "completed",
        "arguments": arguments, "call_id": call_id, "name": name})
}

fn oks(events: Vec<TurnEvent>) -> Outcome {
    events.into_iter().map(Ok).collect()
}

fn assert_no_token(text: &str) {
    let token = test_token();
    assert!(!text.contains(&token), "the token leaked into: {text}");
    assert!(!text.contains(&token[..12]), "a token prefix leaked into: {text}");
    assert!(!text.contains(TOKEN_MIDDLE), "a token fragment leaked into: {text}");
}

fn assistant_message_from(outcome: &Outcome) -> Message {
    let mut content: Vec<Block> = Vec::new();
    for item in outcome {
        match item.as_ref().unwrap() {
            TurnEvent::TextDelta(delta) => match content.last_mut() {
                Some(Block::Text(text)) => text.push_str(delta),
                _ => content.push(Block::Text(delta.clone())),
            },
            TurnEvent::ToolCall { id, name, arguments } => {
                content.push(Block::ToolUse { id: id.clone(), name: name.clone(), arguments: arguments.clone() })
            }
            TurnEvent::Opaque(json) => {
                content.push(Block::Opaque { provider: ProviderKind::OpenAi, json: json.clone() })
            }
            TurnEvent::Usage(_) | TurnEvent::Model(_) | TurnEvent::Done(_) => {}
        }
    }
    Message { role: Role::Assistant, content }
}

struct RotatingTokens {
    calls: AtomicUsize,
}

#[async_trait]
impl TokenSource for RotatingTokens {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        Ok(Secret::new(rotated_token(self.calls.fetch_add(1, Ordering::SeqCst))))
    }
}

struct FailingTokens;

#[async_trait]
impl TokenSource for FailingTokens {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        Err(ProviderError::new(ErrorKind::Auth, None, "the subscription login has expired"))
    }
}

struct HangingTokens;

#[async_trait]
impl TokenSource for HangingTokens {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        std::future::pending().await
    }
}

async fn silent_server() -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut held: Vec<TcpStream> = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    (format!("http://{address}"), task)
}

async fn late_header_server(header_delay: Duration) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else { return };
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer).await;
        tokio::time::sleep(header_delay).await;
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n5\r\n: hi\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        std::future::pending::<()>().await;
    });
    (format!("http://{address}"), task)
}

fn sse_event(data: Value) -> String {
    format!("event: {}\ndata: {data}\n\n", data["type"].as_str().unwrap())
}

fn call_added(index: usize) -> String {
    sse_event(json!({"type": "response.output_item.added", "output_index": index,
        "item": {"id": format!("fc_{index}"), "type": "function_call", "status": "in_progress",
            "arguments": "", "call_id": format!("call_{index}"), "name": "grep"}}))
}

fn call_done(index: usize, arguments: &str) -> String {
    sse_event(json!({"type": "response.output_item.done", "output_index": index,
        "item": {"id": format!("fc_{index}"), "type": "function_call", "status": "completed",
            "arguments": arguments, "call_id": format!("call_{index}"), "name": "grep"}}))
}

fn completed() -> String {
    sse_event(json!({"type": "response.completed", "response": {"id": "resp_x", "status": "completed",
        "usage": {"input_tokens": 3, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 1}}}))
}

async fn run_large(body: &str) -> Outcome {
    run(vec![canned(200, "text/event-stream", body, 64 * 1024)]).await.0
}

fn tool_calls_in(outcome: &Outcome) -> usize {
    outcome.iter().filter(|item| matches!(item, Ok(TurnEvent::ToolCall { .. }))).count()
}

#[test]
fn kind_and_locality_are_openai_cloud() {
    let provider = OpenAiProvider::new(static_tokens(), None, Timeouts::default()).unwrap();
    assert_eq!(provider.kind(), ProviderKind::OpenAi);
    assert_eq!(provider.locality(), Locality::Cloud);
}

#[tokio::test]
async fn a_plain_text_turn_streams_deltas_usage_and_end_turn() {
    let expected = oks(vec![text("Hello"), text(", wörld"), usage(25, 12, 0), TurnEvent::Done(StopReason::EndTurn)]);
    for line_ending in ["\n", "\r\n"] {
        let body = fixture("text").replace('\n', line_ending);
        for chunk_size in [1, 7, 64, body.len()] {
            let (outcome, _server) = run(vec![canned(200, "text/event-stream", &body, chunk_size)]).await;
            assert_eq!(outcome, expected, "line ending {line_ending:?}, chunk size {chunk_size}");
        }
    }
}

#[tokio::test]
async fn a_function_call_item_becomes_a_tool_call_and_an_opaque_item() {
    let outcome = run_fixture("function_call").await;
    assert_eq!(
        outcome,
        oks(vec![
            text("Checking."),
            tool_call("call_01", "read_file", json!({"path": "/etc/hosts"})),
            TurnEvent::Opaque(call_item("call_01", "read_file", "{\"path\":\"/etc/hosts\"}")),
            usage(25, 40, 0),
            TurnEvent::Done(StopReason::ToolUse),
        ])
    );
}

#[tokio::test]
async fn parallel_function_calls_keep_their_order_and_ids_and_empty_arguments_become_an_empty_object() {
    let outcome = run_fixture("parallel_calls").await;
    assert_eq!(
        outcome,
        oks(vec![
            tool_call("call_a", "disk_usage", json!({"path": "/"})),
            TurnEvent::Opaque(call_item("call_a", "disk_usage", "{\"path\":\"/\"}")),
            tool_call("call_b", "uptime", json!({})),
            TurnEvent::Opaque(call_item("call_b", "uptime", "")),
            usage(25, 30, 0),
            TurnEvent::Done(StopReason::ToolUse),
        ])
    );
}

#[tokio::test]
async fn reasoning_items_are_returned_as_opaque_and_resent_unchanged_on_the_next_request() {
    let reasoning = json!({"id": "rs_01", "type": "reasoning", "summary": [], "encrypted_content": "gAAAAenc-blob-01"});
    let server = FixtureServer::start(vec![sse(fixture("reasoning")), sse(fixture("text"))]);
    let provider = provider_for(server.base_url());

    let first = outcome_of(&provider, request()).await;
    assert_eq!(
        first,
        oks(vec![
            TurnEvent::Opaque(reasoning.clone()),
            tool_call("call_r", "uptime", json!({})),
            TurnEvent::Opaque(call_item("call_r", "uptime", "{}")),
            usage(40, 50, 0),
            TurnEvent::Done(StopReason::ToolUse),
        ])
    );

    let second_turn = TurnRequest {
        messages: vec![
            Message::user_text("hi"),
            assistant_message_from(&first),
            Message {
                role: Role::User,
                content: vec![Block::ToolResult {
                    id: "call_r".to_string(),
                    text: "up 3 days".to_string(),
                    is_error: false,
                }],
            },
        ],
        ..request()
    };
    let second = outcome_of(&provider, second_turn).await;
    assert!(second.iter().all(Result::is_ok), "{second:?}");

    assert_eq!(
        body_json(&server.requests()[1])["input"],
        json!([
            {"role": "user", "content": "hi"},
            reasoning,
            call_item("call_r", "uptime", "{}"),
            {"type": "function_call_output", "call_id": "call_r", "output": "up 3 days"},
        ])
    );
}

#[tokio::test]
async fn the_request_has_store_false_stream_true_and_the_encrypted_reasoning_include() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let schema = json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]});
    let turn = TurnRequest {
        messages: vec![
            Message::user_text("hi"),
            Message {
                role: Role::Assistant,
                content: vec![
                    Block::Text("let me look".to_string()),
                    Block::ToolUse {
                        id: "call_1".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({"path": "/x"}),
                    },
                ],
            },
            Message {
                role: Role::User,
                content: vec![Block::ToolResult {
                    id: "call_1".to_string(),
                    text: "denied".to_string(),
                    is_error: true,
                }],
            },
        ],
        tools: vec![ToolDef {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            schema: schema.clone(),
        }],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let recorded = &requests[0];
    assert_eq!(recorded.path, "/v1/responses");
    assert_eq!(recorded.header("authorization"), Some(format!("Bearer {}", test_token()).as_str()));
    assert_eq!(recorded.header("content-type"), Some("application/json"));
    assert_eq!(
        body_json(recorded),
        json!({
            "model": "gpt-test",
            "instructions": "be brief",
            "input": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "let me look"},
                {"type": "function_call", "call_id": "call_1", "name": "read_file", "arguments": "{\"path\":\"/x\"}"},
                {"type": "function_call_output", "call_id": "call_1", "output": "denied"},
            ],
            "tools": [{"type": "function", "name": "read_file", "description": "Read a file", "parameters": schema}],
            "stream": true,
            "store": false,
            "include": ["reasoning.encrypted_content"],
            "max_output_tokens": 1024,
        })
    );
}

#[tokio::test]
async fn function_call_output_items_carry_the_call_id() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let turn = TurnRequest {
        messages: vec![Message {
            role: Role::User,
            content: vec![
                Block::ToolResult { id: "call_a".to_string(), text: "one".to_string(), is_error: false },
                Block::ToolResult { id: "call_b".to_string(), text: "two".to_string(), is_error: false },
            ],
        }],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(
        body_json(&server.requests()[0])["input"],
        json!([
            {"type": "function_call_output", "call_id": "call_a", "output": "one"},
            {"type": "function_call_output", "call_id": "call_b", "output": "two"},
        ])
    );
}

#[tokio::test]
async fn a_tool_use_is_sent_once_and_only_as_its_opaque_item_when_both_are_present() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let kept = call_item("call_kept", "uptime", "{}");
    let turn = TurnRequest {
        messages: vec![Message {
            role: Role::Assistant,
            content: vec![
                Block::ToolUse { id: "call_kept".to_string(), name: "uptime".to_string(), arguments: json!({}) },
                Block::Opaque { provider: ProviderKind::OpenAi, json: kept.clone() },
                Block::ToolUse { id: "call_bare".to_string(), name: "grep".to_string(), arguments: json!({"a": 1}) },
            ],
        }],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(
        body_json(&server.requests()[0])["input"],
        json!([
            kept,
            {"type": "function_call", "call_id": "call_bare", "name": "grep", "arguments": "{\"a\":1}"},
        ])
    );
}

#[tokio::test]
async fn other_providers_opaque_blocks_and_empty_text_are_not_sent() {
    let server = FixtureServer::start(vec![sse(fixture("text")), sse(fixture("text"))]);
    let provider = provider_for(server.base_url());
    let turn = TurnRequest {
        system: String::new(),
        messages: vec![
            Message::user_text(""),
            Message {
                role: Role::Assistant,
                content: vec![
                    Block::Opaque {
                        provider: ProviderKind::Anthropic,
                        json: json!({"type": "thinking", "signature": "zzz-anthropic"}),
                    },
                    Block::Text(String::new()),
                    Block::Text("a".to_string()),
                ],
            },
        ],
        ..request()
    };
    let outcome = outcome_of(&provider, turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    let recorded = &server.requests()[0];
    assert!(!String::from_utf8_lossy(&recorded.body).contains("zzz-anthropic"));
    let body = body_json(recorded);
    assert_eq!(body.get("instructions"), None);
    assert_eq!(body.get("tools"), None);
    assert_eq!(body["input"], json!([{"role": "assistant", "content": "a"}]));

    let nothing_left = TurnRequest {
        messages: vec![Message {
            role: Role::User,
            content: vec![Block::Opaque { provider: ProviderKind::Anthropic, json: json!({"type": "x"}) }],
        }],
        ..request()
    };
    let outcome = outcome_of(&provider, nothing_left).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(body_json(&server.requests()[1])["input"], json!([]));
}

#[tokio::test]
async fn the_token_is_fetched_again_for_every_turn() {
    let server =
        FixtureServer::start(vec![sse(fixture("text")), sse(fixture("text")), json_body(200, "{\"data\":[]}")]);
    let tokens = Arc::new(RotatingTokens { calls: AtomicUsize::new(0) });
    let provider = OpenAiProvider::new(tokens.clone(), Some(server.base_url()), Timeouts::default()).unwrap();
    for _ in 0..2 {
        let outcome = outcome_of(&provider, request()).await;
        assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    }
    provider.models().await.unwrap();

    assert_eq!(tokens.calls.load(Ordering::SeqCst), 3);
    let sent: Vec<String> =
        server.requests().iter().map(|recorded| recorded.header("authorization").unwrap().to_string()).collect();
    assert_eq!(sent, (0..3).map(|turn| format!("Bearer {}", rotated_token(turn))).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_token_source_error_fails_the_turn_with_its_kind_and_sends_nothing() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let provider = OpenAiProvider::new(Arc::new(FailingTokens), Some(server.base_url()), Timeouts::default()).unwrap();
    let expected = ProviderError::new(ErrorKind::Auth, None, "the subscription login has expired");
    assert_eq!(outcome_of(&provider, request()).await, vec![Err(expected.clone())]);
    assert_eq!(provider.models().await, Err(expected));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_token_source_that_never_answers_counts_toward_the_turn_deadline() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let timeouts = Timeouts { hard: Duration::from_millis(300), ..Timeouts::default() };
    let provider = OpenAiProvider::new(Arc::new(HangingTokens), Some(server.base_url()), timeouts).unwrap();

    let started = Instant::now();
    assert_eq!(last_error(&outcome_of(&provider, request()).await).kind, ErrorKind::Timeout);
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(3), "took {:?}", started.elapsed());
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn response_failed_maps_error_codes() {
    let outcome = run_fixture("failed_mid_stream").await;
    assert_eq!(outcome.len(), 2, "{outcome:?}");
    assert_eq!(outcome[0], Ok(text("Partial")));
    assert_eq!(last_error(&outcome), ProviderError::new(ErrorKind::Overloaded, None, "The server had an error"));

    let cases = [
        ("context_length_exceeded", ErrorKind::ContextTooLong),
        ("rate_limit_exceeded", ErrorKind::RateLimited { retry_after: None }),
        ("invalid_api_key", ErrorKind::Auth),
        ("authentication", ErrorKind::Auth),
        ("server_error", ErrorKind::Overloaded),
        ("overloaded", ErrorKind::Overloaded),
        ("invalid_request_error", ErrorKind::InvalidRequest),
        ("something_new", ErrorKind::Protocol),
    ];
    for (code, kind) in cases {
        let failed = sse_event(json!({"type": "response.failed",
            "response": {"id": "resp_x", "status": "failed", "error": {"code": code, "message": "m"}}}));
        let flat = sse_event(json!({"type": "error", "code": code, "message": "m", "param": null}));
        let nested = sse_event(json!({"type": "error", "error": {"type": code, "code": null, "message": "m"}}));
        for body in [failed, flat, nested] {
            let (outcome, _server) = run(vec![sse(&body)]).await;
            assert_eq!(outcome, vec![Err(ProviderError::new(kind, None, "m"))], "{code}: {body}");
        }
    }
}

#[tokio::test]
async fn usage_reports_cached_tokens_inside_input_tokens() {
    let outcome = run_fixture("cached_usage").await;
    assert_eq!(outcome, oks(vec![text("ok"), usage(1060, 30, 1000), TurnEvent::Done(StopReason::EndTurn)]));
}

#[tokio::test]
async fn response_incomplete_maps_its_reason_to_a_stop_reason() {
    let outcome = run_fixture("incomplete").await;
    assert_eq!(outcome, oks(vec![text("long"), usage(25, 64, 0), TurnEvent::Done(StopReason::MaxTokens)]));

    for (reason, expected) in [("content_filter", StopReason::Refusal), ("max_messages", StopReason::Other)] {
        let body = sse_event(json!({"type": "response.incomplete",
            "response": {"status": "incomplete", "incomplete_details": {"reason": reason}}}));
        let (outcome, _server) = run(vec![sse(&body)]).await;
        assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(expected))), "{reason}");
    }
}

#[tokio::test]
async fn a_stream_without_response_completed_is_a_protocol_error() {
    let outcome = run_fixture("cut_before_completed").await;
    assert_eq!(outcome.len(), 2, "{outcome:?}");
    assert_eq!(outcome[0], Ok(text("Hi")));
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);

    for (content_type, body) in [
        ("text/html", "<html><body>gateway says hi</body></html>"),
        ("application/json", "{\"id\":\"resp_01\",\"object\":\"response\",\"output\":[]}"),
        ("text/event-stream", ""),
    ] {
        let (outcome, _server) = run(vec![canned(200, content_type, body, 1024)]).await;
        assert_eq!(outcome.len(), 1, "{content_type}: {outcome:?}");
        assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol, "{content_type}");
    }
}

#[tokio::test]
async fn an_unparsable_event_is_a_protocol_error() {
    let (outcome, _server) = run(vec![sse("event: response.output_text.delta\ndata: {not json\n\n")]).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn invalid_function_call_arguments_are_a_protocol_error() {
    let outcome = run_fixture("invalid_arguments").await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn function_call_bookkeeping_violations_are_protocol_errors() {
    let bodies = [
        call_added(0) + &completed(),
        call_added(0) + &call_added(0) + &call_done(0, "{}") + &completed(),
        call_done(3, "{}") + &completed(),
        call_added(0)
            + &sse_event(json!({"type": "response.output_item.done", "output_index": 0,
                "item": {"type": "function_call", "call_id": "call_0", "name": "grep", "arguments": 7}}))
            + &completed(),
    ];
    for body in bodies {
        let outcome = run_large(&body).await;
        assert!(matches!(outcome.last(), Some(Err(error)) if error.kind == ErrorKind::Protocol), "{body}: {outcome:?}");
        assert_eq!(tool_calls_in(&outcome), 0, "{body}");
    }
}

#[tokio::test]
async fn too_many_open_function_calls_are_a_protocol_error() {
    let body: String = (0..=MAX_OPEN_FUNCTION_CALLS).map(call_added).collect::<String>() + &completed();
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);

    let body: String = (0..MAX_OPEN_FUNCTION_CALLS).map(call_added).collect::<String>()
        + &(0..MAX_OPEN_FUNCTION_CALLS).map(|index| call_done(index, "{}")).collect::<String>()
        + &completed();
    let outcome = run_large(&body).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(tool_calls_in(&outcome), MAX_OPEN_FUNCTION_CALLS);
}

#[tokio::test]
async fn oversized_function_call_arguments_are_a_protocol_error_that_does_not_echo_them() {
    let arguments = format!("{{\"a\":\"{}\"}}", "x".repeat(1024 * 1024));
    let body = call_added(0) + &call_done(0, &arguments) + &completed();
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    let error = last_error(&outcome);
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert!(!error.message.contains("xxxx"));
}

#[tokio::test]
async fn status_errors_map_to_kinds() {
    let error_body = |code: &str, message: &str| {
        json!({"error": {"message": message, "type": "invalid_request_error", "param": null, "code": code}}).to_string()
    };
    let mut rate_limited = json_body(429, &error_body("rate_limit_exceeded", "slow down"));
    rate_limited.headers.push(("retry-after".to_string(), "7".to_string()));
    let server = FixtureServer::start(vec![
        json_body(401, &error_body("invalid_api_key", "Incorrect API key provided")),
        rate_limited,
        json_body(503, &error_body("server_error", "overloaded")),
        json_body(
            400,
            &error_body(
                "context_length_exceeded",
                "Your input exceeds the context window of this model. Please adjust your input and try again.",
            ),
        ),
    ]);
    let provider = provider_for(server.base_url());
    let expected = [
        (ErrorKind::Auth, 401),
        (ErrorKind::RateLimited { retry_after: Some(Duration::from_secs(7)) }, 429),
        (ErrorKind::Overloaded, 503),
        (ErrorKind::ContextTooLong, 400),
    ];
    for (kind, status) in expected {
        let outcome = outcome_of(&provider, request()).await;
        assert_eq!(outcome.len(), 1, "{status}: {outcome:?}");
        let error = last_error(&outcome);
        assert_eq!((error.kind, error.status), (kind, Some(status)));
    }
}

#[tokio::test]
async fn models_lists_ids() {
    let listing = json!({
        "object": "list",
        "data": [
            {"id": "gpt-test", "object": "model", "created": 1_700_000_000, "owned_by": "system"},
            {"id": "gpt-test-mini", "object": "model", "created": 1_700_000_000, "owned_by": "system"},
        ],
    });
    let server = FixtureServer::start(vec![
        json_body(200, &listing.to_string()),
        json_body(
            401,
            "{\"error\":{\"message\":\"bad\",\"type\":\"invalid_request_error\",\"code\":\"invalid_api_key\"}}",
        ),
        json_body(200, "<html>not json</html>"),
    ]);
    let provider = provider_for(server.base_url());
    assert_eq!(
        provider.models().await.unwrap(),
        vec![
            ModelInfo { id: "gpt-test".to_string(), display_name: None, ..ModelInfo::default() },
            ModelInfo { id: "gpt-test-mini".to_string(), display_name: None, ..ModelInfo::default() },
        ]
    );
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Auth);
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Protocol);

    let recorded = &server.requests()[0];
    assert_eq!(recorded.path, "/v1/models");
    assert_eq!(recorded.header("authorization"), Some(format!("Bearer {}", test_token()).as_str()));
}

#[tokio::test]
async fn base_url_override_is_used() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let provider = provider_for(format!("{}/", server.base_url()));
    let outcome = outcome_of(&provider, request()).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(server.requests()[0].path, "/v1/responses");

    let default = OpenAiProvider::new(static_tokens(), None, Timeouts::default()).unwrap();
    assert!(format!("{default:?}").contains("https://api.openai.com"));
}

#[tokio::test]
async fn the_token_appears_only_in_the_authorization_header() {
    let server = FixtureServer::start(vec![sse(fixture("function_call")), json_body(200, "{\"data\":[]}")]);
    let provider = provider_for(server.base_url());
    let outcome = outcome_of(&provider, request()).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    provider.models().await.unwrap();

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    for recorded in requests {
        assert_eq!(recorded.header("authorization"), Some(format!("Bearer {}", test_token()).as_str()));
        assert_no_token(&recorded.path);
        assert_no_token(&String::from_utf8_lossy(&recorded.body));
        for (name, value) in &recorded.headers {
            if !name.eq_ignore_ascii_case("authorization") {
                assert_no_token(value);
            }
        }
    }
    assert_no_token(&format!("{outcome:?}"));
}

#[tokio::test]
async fn no_error_or_debug_output_contains_the_token() {
    let token = test_token();
    let echo = |message: String| {
        json!({"error": {"message": message, "type": "invalid_request_error", "code": "invalid_api_key"}}).to_string()
    };
    let server = FixtureServer::start(vec![
        json_body(401, &echo(format!("Incorrect API key provided: {token} (Bearer {token})"))),
        json_body(401, &echo(format!("{}{token}", "x".repeat(185)))),
        sse(&sse_event(json!({"type": "error", "code": "invalid_api_key", "message": format!("key {token} revoked")}))),
        sse(&sse_event(json!({"type": "response.failed",
            "response": {"error": {"code": "invalid_api_key", "message": format!("Bearer {token} was revoked")}}}))),
        json_body(401, &echo(format!("{}{token}", "y".repeat(150)))),
    ]);
    let provider = provider_for(server.base_url());
    let mut texts = vec![format!("{provider:?}")];
    for _ in 0..4 {
        let outcome = outcome_of(&provider, request()).await;
        let error = last_error(&outcome);
        assert_eq!(error.kind, ErrorKind::Auth);
        assert!(error.message.contains(REDACTED), "{error:?}");
        texts.push(format!("{error} {error:?} {outcome:?}"));
    }
    let models_error = provider.models().await.unwrap_err();
    assert!(models_error.message.contains(REDACTED));
    texts.push(format!("{models_error} {models_error:?}"));

    let refused = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let unreachable = provider_for(format!("http://{refused}"));
    let error = last_error(&outcome_of(&unreachable, request()).await);
    assert_eq!(error.kind, ErrorKind::Network);
    texts.push(format!("{error} {error:?} {:?}", unreachable.models().await));

    let (silent_url, _silent) = silent_server().await;
    let timeouts = Timeouts { hard: Duration::from_millis(200), ..Timeouts::default() };
    let stalled = OpenAiProvider::new(static_tokens(), Some(silent_url), timeouts).unwrap();
    let error = last_error(&outcome_of(&stalled, request()).await);
    assert_eq!(error.kind, ErrorKind::Timeout);
    texts.push(format!("{error} {error:?} {stalled:?}"));

    let failing = OpenAiProvider::new(Arc::new(FailingTokens), None, Timeouts::default()).unwrap();
    texts.push(format!("{failing:?} {:?}", outcome_of(&failing, request()).await));

    for text in &texts {
        assert_no_token(text);
    }
}

#[tokio::test]
async fn the_hard_cap_covers_a_server_that_never_sends_headers() {
    let (url, _server) = silent_server().await;
    let timeouts =
        Timeouts { connect: Duration::from_secs(5), idle: Duration::from_secs(10), hard: Duration::from_millis(300) };
    let provider = OpenAiProvider::new(static_tokens(), Some(url), timeouts).unwrap();

    let started = Instant::now();
    let outcome = outcome_of(&provider, request()).await;
    assert_eq!(last_error(&outcome).kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(3), "took {:?}", started.elapsed());

    let started = Instant::now();
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(3), "took {:?}", started.elapsed());
}

#[tokio::test]
async fn the_stream_gets_only_the_budget_left_after_the_headers() {
    let (url, _server) = late_header_server(Duration::from_secs(1)).await;
    let timeouts =
        Timeouts { connect: Duration::from_secs(5), idle: Duration::from_secs(10), hard: Duration::from_secs(2) };
    let provider = OpenAiProvider::new(static_tokens(), Some(url), timeouts).unwrap();

    let started = Instant::now();
    let outcome = outcome_of(&provider, request()).await;
    let elapsed = started.elapsed();
    assert_eq!(last_error(&outcome).kind, ErrorKind::Timeout, "{outcome:?}");
    assert!(elapsed < Duration::from_millis(2900), "took {elapsed:?}");
}

fn call_item_with_arguments_of(bytes: usize) -> Value {
    let arguments = format!("{{\"a\":\"{}\"}}", "x".repeat(bytes - "{\"a\":\"\"}".len()));
    call_item("call_big", "grep", &arguments)
}

#[test]
fn function_call_arguments_past_one_mebibyte_are_refused_by_the_mapper_itself() {
    let error = super::tool_call(&call_item_with_arguments_of(MAX_TOOL_ARGUMENT_BYTES + 1), false).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert!(!error.message.contains("xxxx"));
    assert!(matches!(
        super::tool_call(&call_item_with_arguments_of(MAX_TOOL_ARGUMENT_BYTES), false),
        Ok(TurnEvent::ToolCall { .. })
    ));
}

#[tokio::test]
async fn a_completed_response_that_repeats_its_output_items_yields_each_call_once() {
    let item = call_item("call_0", "grep", "{}");
    let body = call_added(0)
        + &call_done(0, "{}")
        + &sse_event(json!({"type": "response.completed", "response": {"id": "resp_x", "status": "completed",
            "output": [item], "usage": {"input_tokens": 3, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 1}}}));
    let outcome = run_large(&body).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(tool_calls_in(&outcome), 1);
    assert_eq!(outcome.iter().filter(|item| matches!(item, Ok(TurnEvent::Opaque(_)))).count(), 1);
    assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(StopReason::ToolUse))));
}

#[tokio::test]
async fn a_completed_response_with_an_open_call_is_a_protocol_error_whatever_its_incomplete_details() {
    for reason in ["max_output_tokens", "content_filter", "other"] {
        let body = call_added(0)
            + &sse_event(json!({"type": "response.completed", "response": {"status": "completed",
                "incomplete_details": {"reason": reason}}}));
        let outcome = run_large(&body).await;
        assert_eq!(outcome.len(), 1, "{reason}: {outcome:?}");
        assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol, "{reason}");
    }
}

#[tokio::test]
async fn refusal_deltas_reach_the_owner_as_text() {
    let body = sse_event(json!({"type": "response.refusal.delta", "item_id": "msg_0", "output_index": 0,
            "content_index": 0, "delta": "I can't help"}))
        + &sse_event(json!({"type": "response.refusal.delta", "item_id": "msg_0", "output_index": 0,
            "content_index": 0, "delta": ""}))
        + &sse_event(json!({"type": "response.refusal.done", "item_id": "msg_0", "output_index": 0,
            "content_index": 0, "refusal": "I can't help"}))
        + &completed();
    let outcome = run_large(&body).await;
    assert_eq!(outcome, oks(vec![text("I can't help"), usage(3, 1, 0), TurnEvent::Done(StopReason::EndTurn)]));
}

fn plan_provider(server: &FixtureServer) -> OpenAiProvider {
    OpenAiProvider::chatgpt_plan(static_tokens(), Some(server.base_url()), Timeouts::default()).unwrap()
}

fn with_a_tool(model: &str) -> TurnRequest {
    let tool = ToolDef {
        name: "read_logs".to_string(),
        description: "Read logs".to_string(),
        schema: json!({"type": "object"}),
    };
    TurnRequest { model: model.to_string(), tools: vec![tool], ..request() }
}

#[tokio::test]
async fn a_chatgpt_plan_request_groups_tools_in_a_namespace_and_sends_no_output_limit() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let provider = plan_provider(&server);

    outcome_of(&provider, with_a_tool("gpt-test")).await;

    assert_eq!(provider.kind(), ProviderKind::ChatGpt);
    assert_eq!(provider.locality(), Locality::Cloud);
    assert_eq!(server.requests()[0].path, "/v1/responses");
    let body = body_json(&server.requests()[0]);
    assert_eq!(body.get("max_output_tokens"), None);
    assert_eq!(body["store"], json!(false));
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["instructions"], json!("be brief"));
    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    assert_eq!(body["tools"][0]["type"], json!("namespace"));
    assert_eq!(body["tools"][0]["name"], json!("porthmos"));
    assert_eq!(body["tools"][0]["tools"][0]["name"], json!("read_logs"));
    assert_eq!(body["tools"][0]["tools"][0]["type"], json!("function"));
}

#[tokio::test]
async fn a_chatgpt_plan_turn_resends_its_own_opaque_items_and_not_the_api_ones() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let opaque = |provider, id: &str| Block::Opaque { provider, json: json!({"type": "reasoning", "id": id}) };
    let content = vec![opaque(ProviderKind::ChatGpt, "mine"), opaque(ProviderKind::OpenAi, "other")];
    let turn = TurnRequest { messages: vec![Message { role: Role::Assistant, content }], ..request() };

    outcome_of(&plan_provider(&server), turn).await;

    assert_eq!(body_json(&server.requests()[0])["input"], json!([{"type": "reasoning", "id": "mine"}]));
}

#[tokio::test]
async fn the_automatic_model_is_the_first_one_the_plan_lists() {
    let models = r#"{"models":[
        {"slug":"hidden","visibility":"hide"},
        {"slug":"gpt-first","display_name":"First","visibility":"list"},
        {"slug":"gpt-second","visibility":"list"}]}"#;
    let server = FixtureServer::start(vec![json_body(200, models), sse(fixture("text")), sse(fixture("text"))]);
    let provider = plan_provider(&server);

    outcome_of(&provider, with_a_tool("auto")).await;
    outcome_of(&provider, with_a_tool("auto")).await;

    let paths: Vec<String> = server.requests().iter().map(|recorded| recorded.path.clone()).collect();
    assert_eq!(paths, ["/v1/models", "/v1/responses", "/v1/responses"]);
    assert_eq!(body_json(&server.requests()[1])["model"], json!("gpt-first"));
    assert_eq!(body_json(&server.requests()[2])["model"], json!("gpt-first"));
}

#[tokio::test]
async fn a_plan_with_no_listed_model_refuses_the_automatic_choice() {
    let server = FixtureServer::start(vec![json_body(200, r#"{"models":[]}"#)]);

    let outcome = outcome_of(&plan_provider(&server), with_a_tool("auto")).await;

    assert_eq!(last_error(&outcome).kind, ErrorKind::InvalidRequest);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn a_namespaced_call_name_reaches_the_runtime_unqualified() {
    let body = fixture("function_call").replace(r#""name":""#, r#""name":"porthmos."#);
    let server = FixtureServer::start(vec![sse(&body)]);

    let outcome = outcome_of(&plan_provider(&server), with_a_tool("gpt-test")).await;

    let names: Vec<String> = outcome
        .iter()
        .filter_map(|event| match event {
            Ok(TurnEvent::ToolCall { name, .. }) => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert!(!names.is_empty() && names.iter().all(|name| !name.contains('.')), "{names:?}");
}

#[tokio::test]
async fn plan_usage_failures_mid_stream_have_their_own_kinds() {
    for (code, kind) in [
        ("subscription_sharing_usage_limit_exceeded", ErrorKind::UsageLimit),
        ("subscription_sharing_usage_unavailable", ErrorKind::Overloaded),
        ("subscription_sharing_user_not_eligible", ErrorKind::NotEligible),
        ("subscription_sharing_unsupported_capability", ErrorKind::InvalidRequest),
    ] {
        let failed = json!({"type": "response.failed", "response": {"error": {"code": code, "message": "no"}}});
        let server = FixtureServer::start(vec![sse(&format!("data: {failed}\n\n"))]);

        let outcome = outcome_of(&plan_provider(&server), with_a_tool("gpt-test")).await;

        assert_eq!(last_error(&outcome).kind, kind, "{code}");
    }
}

#[derive(Default)]
struct Watched(AtomicUsize);

#[async_trait]
impl TokenSource for Watched {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        Ok(Secret::new(test_token()))
    }

    async fn rejected(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn a_refused_token_is_reported_back_to_its_source() {
    for (status, reported) in [(401, 1), (500, 0)] {
        let server = FixtureServer::start(vec![json_body(status, "{}")]);
        let tokens = Arc::new(Watched::default());
        let provider =
            OpenAiProvider::chatgpt_plan(tokens.clone(), Some(server.base_url()), Timeouts::default()).unwrap();

        outcome_of(&provider, with_a_tool("gpt-test")).await;

        assert_eq!(tokens.0.load(Ordering::SeqCst), reported, "{status}");
    }
}

#[tokio::test]
async fn plan_limits_and_eligibility_have_their_own_kinds_before_and_during_the_stream() {
    for (status, code, kind) in [
        (429, "subscription_sharing_usage_limit_exceeded", ErrorKind::UsageLimit),
        (403, "subscription_sharing_user_not_eligible", ErrorKind::NotEligible),
        (403, "subscription_sharing_route_not_supported", ErrorKind::NotEligible),
        (403, "chatpass_v2_scope_not_authorized", ErrorKind::NotEligible),
        (403, "chatpass_v2_invalid_authorization_context", ErrorKind::NotEligible),
    ] {
        let body = json!({"error": {"code": code, "message": "no"}}).to_string();
        let server = FixtureServer::start(vec![json_body(status, &body)]);
        let outcome = outcome_of(&plan_provider(&server), with_a_tool("gpt-test")).await;
        assert_eq!(last_error(&outcome).kind, kind, "{code}");

        let failed = json!({"type": "response.failed", "response": {"error": {"code": code, "message": "no"}}});
        let server = FixtureServer::start(vec![sse(&format!("data: {failed}\n\n"))]);
        let outcome = outcome_of(&plan_provider(&server), with_a_tool("gpt-test")).await;
        assert_eq!(last_error(&outcome).kind, kind, "{code}");
    }
}

#[tokio::test]
async fn the_api_key_route_leaves_call_names_alone() {
    let body = fixture("function_call").replace(r#""name":""#, r#""name":"porthmos."#);

    let (outcome, _server) = run(vec![sse(&body)]).await;

    assert!(outcome.iter().any(|event| matches!(
        event,
        Ok(TurnEvent::ToolCall { name, .. }) if name.starts_with("porthmos.")
    )));
}

#[tokio::test]
async fn the_api_list_keeps_chat_models_only_in_order() {
    let ids = [
        "whisper-1",
        "gpt-test-mini",
        "text-embedding-3-small",
        "tts-1",
        "dall-e-3",
        "omni-moderation-latest",
        "babbage-002",
        "davinci-002",
        "gpt-4o-realtime-preview",
        "gpt-4o-audio-preview",
        "gpt-4o-transcribe",
        "gpt-image-1",
        "sora-2",
        "gpt-test",
        "o3",
    ];
    let data: Vec<_> = ids.iter().map(|id| json!({"id": id, "object": "model"})).collect();
    let server = FixtureServer::start(vec![json_body(200, &json!({"data": data}).to_string())]);

    let listed = provider_for(server.base_url()).models().await.unwrap();

    let listed: Vec<&str> = listed.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(listed, ["gpt-test", "gpt-test-mini", "o3"]);
}

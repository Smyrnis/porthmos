use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::*;
use crate::secret::REDACTED;
use crate::testing::server::{Canned, FixtureServer, RecordedRequest};
use crate::{Block, ErrorKind, Message, Role, StopReason, ToolDef, TurnEvent, Usage};

type Outcome = Vec<Result<TurnEvent, ProviderError>>;

const KEY_MIDDLE: &str = "Pq9Lm2Rt";

fn test_key() -> String {
    ["sk-ant", "-api03-", "Zq7XwPq9", "Lm2RtUv4", "-fixture"].concat()
}

fn fixture(name: &str) -> &'static str {
    match name {
        "text" => include_str!("fixtures/text.sse"),
        "tool_call" => include_str!("fixtures/tool_call.sse"),
        "parallel_tools" => include_str!("fixtures/parallel_tools.sse"),
        "split_arguments" => include_str!("fixtures/split_arguments.sse"),
        "invalid_arguments" => include_str!("fixtures/invalid_arguments.sse"),
        "error_mid_stream" => include_str!("fixtures/error_mid_stream.sse"),
        "cut_after_message_delta" => include_str!("fixtures/cut_after_message_delta.sse"),
        "cache_usage" => include_str!("fixtures/cache_usage.sse"),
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

fn provider_for(base_url: String) -> AnthropicProvider {
    AnthropicProvider::new(Secret::new(test_key()), Some(base_url), Timeouts::default()).unwrap()
}

fn request() -> TurnRequest {
    TurnRequest {
        model: "claude-sonnet-5-5".to_string(),
        system: "be brief".to_string(),
        messages: vec![Message::user_text("hi")],
        tools: Vec::new(),
        max_output_tokens: 1024,
    }
}

async fn outcome_of(provider: &AnthropicProvider, request: TurnRequest) -> Outcome {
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

fn oks(events: Vec<TurnEvent>) -> Outcome {
    events.into_iter().map(Ok).collect()
}

fn ephemeral() -> Value {
    json!({"type": "ephemeral"})
}

fn assert_no_key(text: &str) {
    let key = test_key();
    assert!(!text.contains(&key), "the key leaked into: {text}");
    assert!(!text.contains(&key[..12]), "a key prefix leaked into: {text}");
    assert!(!text.contains(KEY_MIDDLE), "a key fragment leaked into: {text}");
}

#[test]
#[should_panic(expected = "a key fragment leaked")]
fn assert_no_key_catches_a_fragment_from_the_middle_of_the_key() {
    assert!(test_key().contains(KEY_MIDDLE));
    assert_no_key(&format!("echoed ...{KEY_MIDDLE}..."));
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

#[test]
fn kind_and_locality_are_anthropic_cloud() {
    let provider = AnthropicProvider::new(Secret::new(test_key()), None, Timeouts::default()).unwrap();
    assert_eq!(provider.kind(), ProviderKind::Anthropic);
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
async fn one_tool_call_arrives_complete_with_parsed_arguments() {
    let outcome = run_fixture("tool_call").await;
    assert_eq!(
        outcome,
        oks(vec![
            text("Checking."),
            tool_call("toolu_01", "read_file", json!({"path": "/etc/hosts"})),
            usage(25, 40, 0),
            TurnEvent::Done(StopReason::ToolUse),
        ])
    );
}

#[tokio::test]
async fn parallel_tool_calls_keep_their_order_and_ids() {
    let outcome = run_fixture("parallel_tools").await;
    assert_eq!(
        outcome,
        oks(vec![
            tool_call("toolu_a", "disk_usage", json!({"path": "/"})),
            tool_call("toolu_b", "uptime", json!({})),
            usage(25, 30, 0),
            TurnEvent::Done(StopReason::ToolUse),
        ])
    );
}

#[tokio::test]
async fn tool_arguments_split_across_many_deltas_are_reassembled() {
    let arguments = json!({"pattern": "café ☕", "lines": [1, 2, 3], "deep": {"a": null}});
    for chunk_size in [1, 3, 4096] {
        let (outcome, _server) =
            run(vec![canned(200, "text/event-stream", fixture("split_arguments"), chunk_size)]).await;
        assert_eq!(
            outcome,
            oks(vec![
                tool_call("toolu_s", "grep", arguments.clone()),
                usage(25, 22, 0),
                TurnEvent::Done(StopReason::ToolUse),
            ]),
            "chunk size {chunk_size}"
        );
    }
}

#[tokio::test]
async fn invalid_tool_argument_json_is_a_protocol_error() {
    let outcome = run_fixture("invalid_arguments").await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn an_error_event_mid_stream_becomes_a_typed_error_after_the_earlier_events() {
    let outcome = run_fixture("error_mid_stream").await;
    assert_eq!(outcome.len(), 2, "{outcome:?}");
    assert_eq!(outcome[0], Ok(text("Partial")));
    assert_eq!(last_error(&outcome), ProviderError::new(ErrorKind::Overloaded, None, "Overloaded"));
}

#[tokio::test]
async fn stream_error_types_map_to_kinds() {
    let cases = [
        ("overloaded_error", ErrorKind::Overloaded),
        ("rate_limit_error", ErrorKind::RateLimited { retry_after: None }),
        ("authentication_error", ErrorKind::Auth),
        ("permission_error", ErrorKind::Auth),
        ("invalid_request_error", ErrorKind::InvalidRequest),
        ("api_error", ErrorKind::Network),
        ("something_new", ErrorKind::Protocol),
    ];
    for (error_type, kind) in cases {
        let body = format!(
            "event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"{error_type}\",\"message\":\"m\"}}}}\n\n"
        );
        let (outcome, _server) = run(vec![sse(&body)]).await;
        assert_eq!(outcome, vec![Err(ProviderError::new(kind, None, "m"))], "{error_type}");
    }
}

#[tokio::test]
async fn a_stream_that_ends_without_message_stop_is_a_protocol_error() {
    let outcome = run_fixture("cut_after_message_delta").await;
    assert_eq!(outcome.len(), 2, "{outcome:?}");
    assert_eq!(outcome[0], Ok(text("Hi")));
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);

    for (content_type, body) in [
        ("text/html", "<html><body>gateway says hi</body></html>"),
        ("application/json", "{\"id\":\"msg_01\",\"type\":\"message\",\"content\":[]}"),
        ("text/event-stream", ""),
    ] {
        let (outcome, _server) = run(vec![canned(200, content_type, body, 1024)]).await;
        assert_eq!(outcome.len(), 1, "{content_type}: {outcome:?}");
        assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol, "{content_type}");
    }
}

#[tokio::test]
async fn an_unparsable_event_is_a_protocol_error() {
    let (outcome, _server) = run(vec![sse("event: content_block_delta\ndata: {not json\n\n")]).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn usage_takes_the_latest_cumulative_values_and_counts_cache_tokens_as_input() {
    let outcome = run_fixture("cache_usage").await;
    assert_eq!(outcome, oks(vec![text("ok"), usage(1060, 30, 1000), TurnEvent::Done(StopReason::MaxTokens)]));
}

#[tokio::test]
async fn stop_reasons_map_to_the_shared_set() {
    let cases = [
        ("end_turn", StopReason::EndTurn),
        ("stop_sequence", StopReason::EndTurn),
        ("tool_use", StopReason::ToolUse),
        ("max_tokens", StopReason::MaxTokens),
        ("refusal", StopReason::Refusal),
        ("pause_turn", StopReason::Other),
    ];
    for (reason, expected) in cases {
        let body = fixture("text").replace("\"end_turn\"", &format!("\"{reason}\""));
        let (outcome, _server) = run(vec![sse(&body)]).await;
        assert_eq!(outcome.last(), Some(&Ok(TurnEvent::Done(expected))), "{reason}");
    }
}

#[tokio::test]
async fn the_request_has_the_exact_headers_and_body_shape() {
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
                        id: "toolu_1".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({"path": "/x"}),
                    },
                ],
            },
            Message {
                role: Role::User,
                content: vec![Block::ToolResult {
                    id: "toolu_1".to_string(),
                    text: "denied".to_string(),
                    is_error: true,
                }],
            },
        ],
        tools: vec![
            ToolDef { name: "read_file".to_string(), description: "Read a file".to_string(), schema: schema.clone() },
            ToolDef {
                name: "uptime".to_string(),
                description: "Uptime".to_string(),
                schema: json!({"type": "object"}),
            },
        ],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let recorded = &requests[0];
    assert_eq!(recorded.path, "/v1/messages");
    assert_eq!(recorded.header("x-api-key"), Some(test_key().as_str()));
    assert_eq!(recorded.header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(recorded.header("content-type"), Some("application/json"));
    assert_eq!(recorded.header("authorization"), None);
    assert_eq!(
        body_json(recorded),
        json!({
            "model": "claude-sonnet-5-5",
            "max_tokens": 1024,
            "stream": true,
            "system": [{"type": "text", "text": "be brief", "cache_control": ephemeral()}],
            "tools": [
                {"name": "read_file", "description": "Read a file", "input_schema": schema},
                {"name": "uptime", "description": "Uptime", "input_schema": {"type": "object"}, "cache_control": ephemeral()},
            ],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hi"}]},
                {"role": "assistant", "content": [
                    {"type": "text", "text": "let me look"},
                    {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "/x"}},
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_1", "content": "denied", "is_error": true,
                     "cache_control": ephemeral()},
                ]},
            ],
        })
    );
}

#[tokio::test]
async fn an_opaque_block_of_the_other_provider_is_not_sent() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let thinking = json!({"type": "thinking", "thinking": "", "signature": "sig"});
    let turn = TurnRequest {
        system: String::new(),
        messages: vec![
            Message::user_text("hi"),
            Message {
                role: Role::Assistant,
                content: vec![
                    Block::Opaque { provider: ProviderKind::Anthropic, json: thinking.clone() },
                    Block::Opaque {
                        provider: ProviderKind::OpenAi,
                        json: json!({"type": "reasoning", "encrypted_content": "zzz-openai"}),
                    },
                    Block::Text("a".to_string()),
                ],
            },
            Message {
                role: Role::User,
                content: vec![Block::Opaque { provider: ProviderKind::OpenAi, json: json!({"type": "item"}) }],
            },
            Message::user_text("next"),
        ],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");

    let recorded = &server.requests()[0];
    assert!(!String::from_utf8_lossy(&recorded.body).contains("zzz-openai"));
    let body = body_json(recorded);
    assert_eq!(body.get("system"), None);
    assert_eq!(body.get("tools"), None);
    assert_eq!(
        body["messages"],
        json!([
            {"role": "user", "content": [{"type": "text", "text": "hi"}]},
            {"role": "assistant", "content": [thinking, {"type": "text", "text": "a"}]},
            {"role": "user", "content": [{"type": "text", "text": "next", "cache_control": ephemeral()}]},
        ])
    );
}

#[tokio::test]
async fn status_errors_map_to_kinds() {
    let mut rate_limited =
        json_body(429, "{\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"slow down\"}}");
    rate_limited.headers.push(("retry-after".to_string(), "7".to_string()));
    let server = FixtureServer::start(vec![
        json_body(
            401,
            "{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"invalid x-api-key\"}}",
        ),
        rate_limited,
        json_body(529, "{\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}"),
        json_body(
            400,
            "{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: 210000 tokens > 200000 maximum\"}}",
        ),
    ]);
    let provider = provider_for(server.base_url());
    let expected = [
        (ErrorKind::Auth, 401),
        (ErrorKind::RateLimited { retry_after: Some(Duration::from_secs(7)) }, 429),
        (ErrorKind::Overloaded, 529),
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
        "data": [
            {"type": "model", "id": "claude-sonnet-5-5", "display_name": "Claude Sonnet 5.5", "created_at": "2026-10-01T00:00:00Z"},
            {"type": "model", "id": "claude-haiku-5-5", "created_at": "2026-10-01T00:00:00Z"},
        ],
        "has_more": false,
        "first_id": "claude-sonnet-5-5",
        "last_id": "claude-haiku-5-5",
    });
    let server = FixtureServer::start(vec![
        json_body(200, &listing.to_string()),
        json_body(401, "{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"bad\"}}"),
        json_body(200, "<html>not json</html>"),
    ]);
    let provider = provider_for(server.base_url());
    assert_eq!(
        provider.models().await.unwrap(),
        vec![
            ModelInfo {
                id: "claude-sonnet-5-5".to_string(),
                display_name: Some("Claude Sonnet 5.5".to_string()),
                ..ModelInfo::default()
            },
            ModelInfo { id: "claude-haiku-5-5".to_string(), display_name: None, ..ModelInfo::default() },
        ]
    );
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Auth);
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Protocol);

    let recorded = &server.requests()[0];
    assert_eq!(recorded.path, "/v1/models");
    assert_eq!(recorded.header("x-api-key"), Some(test_key().as_str()));
    assert_eq!(recorded.header("anthropic-version"), Some("2023-06-01"));
}

#[tokio::test]
async fn base_url_override_is_used() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let provider = provider_for(format!("{}/", server.base_url()));
    let outcome = outcome_of(&provider, request()).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(server.requests()[0].path, "/v1/messages");

    let default = AnthropicProvider::new(Secret::new(test_key()), None, Timeouts::default()).unwrap();
    assert!(format!("{default:?}").contains("https://api.anthropic.com"));
}

#[tokio::test]
async fn the_key_is_sent_only_in_the_x_api_key_header() {
    let server = FixtureServer::start(vec![sse(fixture("tool_call")), json_body(200, "{\"data\":[]}")]);
    let provider = provider_for(server.base_url());
    let outcome = outcome_of(&provider, request()).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    provider.models().await.unwrap();

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    for recorded in requests {
        assert_eq!(recorded.header("x-api-key"), Some(test_key().as_str()));
        assert_no_key(&recorded.path);
        assert_no_key(&String::from_utf8_lossy(&recorded.body));
        for (name, value) in &recorded.headers {
            if !name.eq_ignore_ascii_case("x-api-key") {
                assert_no_key(value);
            }
        }
    }
}

#[tokio::test]
async fn no_error_or_debug_output_contains_the_key() {
    let key = test_key();
    let echo = |message: String| {
        json!({"type": "error", "error": {"type": "authentication_error", "message": message}}).to_string()
    };
    let server = FixtureServer::start(vec![
        json_body(401, &echo(format!("invalid x-api-key: {key} (Bearer {key})"))),
        json_body(401, &echo(format!("{}{key}", "x".repeat(185)))),
        sse(&format!("event: error\ndata: {}\n\n", echo(format!("key {key} was revoked")))),
        json_body(401, &echo(format!("{}{key}", "y".repeat(150)))),
    ]);
    let provider = provider_for(server.base_url());
    let mut texts = vec![format!("{provider:?}")];
    for _ in 0..3 {
        let outcome = outcome_of(&provider, request()).await;
        let error = last_error(&outcome);
        assert_eq!(error.kind, ErrorKind::Auth);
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
    let stalled = AnthropicProvider::new(Secret::new(key.clone()), Some(silent_url), timeouts).unwrap();
    let error = last_error(&outcome_of(&stalled, request()).await);
    assert_eq!(error.kind, ErrorKind::Timeout);
    texts.push(format!("{error} {error:?} {stalled:?}"));

    assert!(texts[1].contains(REDACTED), "{}", texts[1]);
    for text in &texts {
        assert_no_key(text);
    }
}

#[tokio::test]
async fn the_hard_cap_covers_a_server_that_never_sends_headers() {
    let (url, _server) = silent_server().await;
    let timeouts =
        Timeouts { connect: Duration::from_secs(5), idle: Duration::from_secs(10), hard: Duration::from_millis(300) };
    let provider = AnthropicProvider::new(Secret::new(test_key()), Some(url), timeouts).unwrap();

    let started = Instant::now();
    let outcome = outcome_of(&provider, request()).await;
    assert_eq!(last_error(&outcome).kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());

    let started = Instant::now();
    assert_eq!(provider.models().await.unwrap_err().kind, ErrorKind::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
}

#[tokio::test]
async fn the_stream_gets_only_the_budget_left_after_the_headers() {
    let (url, _server) = late_header_server(Duration::from_secs(1)).await;
    let timeouts =
        Timeouts { connect: Duration::from_secs(5), idle: Duration::from_secs(10), hard: Duration::from_secs(2) };
    let provider = AnthropicProvider::new(Secret::new(test_key()), Some(url), timeouts).unwrap();

    let started = Instant::now();
    let outcome = outcome_of(&provider, request()).await;
    let elapsed = started.elapsed();
    assert_eq!(last_error(&outcome).kind, ErrorKind::Timeout, "{outcome:?}");
    assert!(elapsed < Duration::from_millis(2900), "took {elapsed:?}");
}

fn sse_event(data: Value) -> String {
    format!("event: {}\ndata: {data}\n\n", data["type"].as_str().unwrap())
}

fn tool_start(index: usize) -> String {
    sse_event(json!({"type": "content_block_start", "index": index,
        "content_block": {"type": "tool_use", "id": format!("toolu_{index}"), "name": "grep", "input": {}}}))
}

fn tool_fragment(index: usize, fragment: &str) -> String {
    sse_event(json!({"type": "content_block_delta", "index": index,
        "delta": {"type": "input_json_delta", "partial_json": fragment}}))
}

fn tool_stop(index: usize) -> String {
    sse_event(json!({"type": "content_block_stop", "index": index}))
}

fn turn_end() -> String {
    sse_event(json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 1}}))
        + &sse_event(json!({"type": "message_stop"}))
}

fn arguments_of_exactly(bytes: usize) -> Vec<String> {
    let filler = bytes - "{\"a\":\"\"}".len();
    let mut fragments = vec!["{\"a\":\"".to_string()];
    fragments.extend((0..filler).step_by(64 * 1024).map(|start| "x".repeat((filler - start).min(64 * 1024))));
    fragments.push("\"}".to_string());
    fragments
}

async fn run_large(body: &str) -> Outcome {
    run(vec![canned(200, "text/event-stream", body, 64 * 1024)]).await.0
}

fn tool_calls_in(outcome: &Outcome) -> usize {
    outcome.iter().filter(|item| matches!(item, Ok(TurnEvent::ToolCall { .. }))).count()
}

#[tokio::test]
async fn tool_arguments_past_the_per_tool_cap_are_a_protocol_error() {
    let mut body = tool_start(0);
    for fragment in arguments_of_exactly(MAX_TOOL_ARGUMENT_BYTES + 1) {
        body += &tool_fragment(0, &fragment);
    }
    body += &(tool_stop(0) + &turn_end());
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{:?}", outcome.iter().map(|item| item.as_ref().err()).collect::<Vec<_>>());
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
    assert!(!last_error(&outcome).message.contains("xxxx"));
}

#[tokio::test]
async fn tool_arguments_at_the_per_tool_cap_are_accepted() {
    let mut body = tool_start(0);
    for fragment in arguments_of_exactly(MAX_TOOL_ARGUMENT_BYTES) {
        body += &tool_fragment(0, &fragment);
    }
    body += &(tool_stop(0) + &turn_end());
    let outcome = run_large(&body).await;
    assert!(outcome.iter().all(Result::is_ok), "{:?}", outcome.last().map(|item| item.as_ref().err()));
    assert_eq!(tool_calls_in(&outcome), 1);
}

#[tokio::test]
async fn open_tool_arguments_past_the_total_cap_are_a_protocol_error() {
    let open_tools = MAX_OPEN_ARGUMENT_BYTES / MAX_TOOL_ARGUMENT_BYTES + 1;
    let per_tool = MAX_OPEN_ARGUMENT_BYTES / open_tools + 1;
    assert!(per_tool < MAX_TOOL_ARGUMENT_BYTES && per_tool * open_tools > MAX_OPEN_ARGUMENT_BYTES);
    let mut body: String = (0..open_tools).map(tool_start).collect();
    for index in 0..open_tools {
        for fragment in arguments_of_exactly(per_tool) {
            body += &tool_fragment(index, &fragment);
        }
    }
    body += &((0..open_tools).map(tool_stop).collect::<String>() + &turn_end());
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{:?}", outcome.last().map(|item| item.as_ref().err()));
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn open_tool_arguments_at_the_total_cap_are_accepted() {
    let open_tools = MAX_OPEN_ARGUMENT_BYTES / MAX_TOOL_ARGUMENT_BYTES;
    let mut body: String = (0..open_tools).map(tool_start).collect();
    for index in 0..open_tools {
        for fragment in arguments_of_exactly(MAX_TOOL_ARGUMENT_BYTES) {
            body += &tool_fragment(index, &fragment);
        }
    }
    body += &((0..open_tools).map(tool_stop).collect::<String>() + &turn_end());
    let outcome = run_large(&body).await;
    assert!(outcome.iter().all(Result::is_ok), "{:?}", outcome.last().map(|item| item.as_ref().err()));
    assert_eq!(tool_calls_in(&outcome), open_tools);
}

#[tokio::test]
async fn too_many_open_tool_blocks_are_a_protocol_error() {
    let body: String = (0..=MAX_OPEN_TOOL_BLOCKS).map(tool_start).collect::<String>() + &turn_end();
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);

    let body: String = (0..MAX_OPEN_TOOL_BLOCKS).map(tool_start).collect::<String>()
        + &(0..MAX_OPEN_TOOL_BLOCKS).map(tool_stop).collect::<String>()
        + &turn_end();
    let outcome = run_large(&body).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(tool_calls_in(&outcome), MAX_OPEN_TOOL_BLOCKS);
}

#[tokio::test]
async fn empty_text_blocks_are_not_sent() {
    let server = FixtureServer::start(vec![sse(fixture("text"))]);
    let turn = TurnRequest {
        messages: vec![
            Message::user_text("hi"),
            Message {
                role: Role::Assistant,
                content: vec![
                    Block::Text(String::new()),
                    Block::ToolUse { id: "toolu_1".to_string(), name: "uptime".to_string(), arguments: json!({}) },
                ],
            },
            Message::user_text(""),
            Message {
                role: Role::User,
                content: vec![Block::ToolResult { id: "toolu_1".to_string(), text: "up".to_string(), is_error: false }],
            },
        ],
        ..request()
    };
    let outcome = outcome_of(&provider_for(server.base_url()), turn).await;
    assert!(outcome.iter().all(Result::is_ok), "{outcome:?}");
    assert_eq!(
        body_json(&server.requests()[0])["messages"],
        json!([
            {"role": "user", "content": [{"type": "text", "text": "hi"}]},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1", "name": "uptime", "input": {}}]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "up", "is_error": false, "cache_control": ephemeral()},
            ]},
        ])
    );
}

#[tokio::test]
async fn a_tool_call_still_open_at_message_stop_is_a_protocol_error() {
    let body = tool_start(0) + &tool_fragment(0, "{}") + &turn_end();
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn a_second_start_for_an_open_tool_block_is_a_protocol_error() {
    let body = tool_start(0) + &tool_fragment(0, "{\"a\":") + &tool_start(0) + &tool_stop(0) + &turn_end();
    let outcome = run_large(&body).await;
    assert_eq!(outcome.len(), 1, "{outcome:?}");
    assert_eq!(last_error(&outcome).kind, ErrorKind::Protocol);
    assert_eq!(tool_calls_in(&outcome), 0);
}

#[test]
fn usage_sums_saturate_instead_of_overflowing() {
    let usage = RawUsage { input: u64::MAX, output: u64::MAX, cache_read: u64::MAX, cache_creation: 7 }.shared();
    assert_eq!(usage, Usage { input_tokens: u64::MAX, output_tokens: u64::MAX, cached_input_tokens: u64::MAX });
}

#[tokio::test]
async fn huge_reported_usage_saturates_in_the_stream() {
    let body = sse_event(json!({"type": "message_start", "message": {"usage":
            {"input_tokens": u64::MAX, "cache_read_input_tokens": u64::MAX, "cache_creation_input_tokens": u64::MAX}}}))
        + &sse_event(
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}),
        )
        + &sse_event(json!({"type": "message_stop"}));
    let outcome = run_large(&body).await;
    assert_eq!(outcome, oks(vec![usage(u64::MAX, 1, u64::MAX), TurnEvent::Done(StopReason::EndTurn)]));
}

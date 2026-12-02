use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::ErrorKind;
use crate::testing::server::{Canned, FixtureServer};

fn rate_limited(seconds: u64) -> ErrorKind {
    ErrorKind::RateLimited { retry_after: Some(Duration::from_secs(seconds)) }
}

fn json_error(kind: &str, message: &str) -> String {
    format!("{{\"type\":\"error\",\"error\":{{\"type\":\"{kind}\",\"message\":\"{message}\"}}}}")
}

fn fragments_token() -> String {
    ["sk", "-test-", "AAAA1234", "bbbb5678"].concat()
}

fn short_timeouts(idle_ms: u64, hard_ms: u64) -> Timeouts {
    Timeouts {
        connect: Duration::from_secs(5),
        idle: Duration::from_millis(idle_ms),
        hard: Duration::from_millis(hard_ms),
    }
}

fn sse_chunk(data: &str) -> (Vec<u8>, Duration) {
    (format!("data: {data}\n\n").into_bytes(), Duration::ZERO)
}

fn sse_response(chunks: Vec<(Vec<u8>, Duration)>, hang_after: bool) -> Canned {
    Canned {
        status: 200,
        headers: vec![("content-type".to_string(), "text/event-stream".to_string())],
        chunks,
        hang_after,
    }
}

async fn get(server_url: &str, timeouts: &Timeouts, token: &str) -> reqwest::Response {
    client(timeouts)
        .unwrap()
        .get(format!("{server_url}/stream"))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .unwrap()
}

fn text_of(error: &ProviderError) -> String {
    format!("{error} {error:?}")
}

#[test]
fn default_timeouts_match_the_spec() {
    let timeouts = Timeouts::default();
    assert_eq!(timeouts.connect, Duration::from_secs(15));
    assert_eq!(timeouts.idle, Duration::from_secs(60));
    assert_eq!(timeouts.hard, Duration::from_secs(300));
}

#[test]
fn authentication_statuses_are_auth() {
    for status in [401, 403] {
        let error = classify(status, None, &json_error("authentication_error", "bad key"));
        assert_eq!(error.kind, ErrorKind::Auth);
        assert_eq!(error.status, Some(status));
        assert_eq!(error.message, "bad key");
    }
}

#[test]
fn rate_limited_parses_retry_after_seconds() {
    assert_eq!(classify(429, Some("7"), "").kind, rate_limited(7));
    assert_eq!(classify(429, Some(" 7 "), "").kind, rate_limited(7));
    assert_eq!(classify(429, Some("0"), "").kind, rate_limited(0));
    assert_eq!(classify(429, Some("7"), "").status, Some(429));
}

#[test]
fn rate_limited_ignores_junk_retry_after() {
    let without = ErrorKind::RateLimited { retry_after: None };
    for junk in ["soon", "", "-3", "1.5", "7s", "Wed, 21 Oct 2026 07:28:00 GMT", "+7 7"] {
        assert_eq!(classify(429, Some(junk), "").kind, without, "{junk:?}");
    }
    assert_eq!(classify(429, None, "").kind, without);
}

#[test]
fn rate_limited_caps_a_huge_retry_after_at_20_seconds() {
    assert_eq!(classify(429, Some("21"), "").kind, rate_limited(20));
    assert_eq!(classify(429, Some("3600"), "").kind, rate_limited(20));
    assert_eq!(classify(429, Some("99999999999999999999999999"), "").kind, rate_limited(20));
    assert_eq!(classify(429, Some("20"), "").kind, rate_limited(20));
}

#[test]
fn overloaded_statuses() {
    for status in [529, 503] {
        assert_eq!(classify(status, None, "").kind, ErrorKind::Overloaded);
    }
}

#[test]
fn timeout_statuses() {
    for status in [408, 504] {
        assert_eq!(classify(status, None, "").kind, ErrorKind::Timeout);
    }
}

#[test]
fn other_server_errors_are_network_with_the_status() {
    for status in [500, 502, 599] {
        let error = classify(status, None, "");
        assert_eq!(error.kind, ErrorKind::Network);
        assert_eq!(error.status, Some(status));
    }
}

#[test]
fn bad_request_statuses_are_invalid_request() {
    for status in [400, 413, 422] {
        let error = classify(status, None, &json_error("invalid_request_error", "messages: field required"));
        assert_eq!(error.kind, ErrorKind::InvalidRequest);
        assert_eq!(error.status, Some(status));
        assert_eq!(error.message, "messages: field required");
    }
}

#[test]
fn other_client_errors_are_invalid_request_and_unexpected_statuses_are_protocol() {
    assert_eq!(classify(404, None, "").kind, ErrorKind::InvalidRequest);
    assert_eq!(classify(409, None, "").kind, ErrorKind::InvalidRequest);
    assert_eq!(classify(302, None, "").kind, ErrorKind::Protocol);
    assert_eq!(classify(200, None, "").kind, ErrorKind::Protocol);
}

#[test]
fn a_message_about_context_length_is_context_too_long() {
    let messages = [
        "prompt is too long: 210000 tokens > 200000 maximum",
        "This model's maximum context length is 128000 tokens",
        "Request exceeds the context window",
        "input is Too Long",
        "maximum number of tokens exceeded",
    ];
    for status in [400, 413, 422] {
        for message in messages {
            let error = classify(status, None, &json_error("invalid_request_error", message));
            assert_eq!(error.kind, ErrorKind::ContextTooLong, "{status} {message}");
        }
    }
}

#[test]
fn an_unrelated_bad_request_mentioning_context_is_not_context_too_long() {
    for message in ["unknown parameter: context", "the context field must be a string"] {
        let error = classify(400, None, &json_error("invalid_request_error", message));
        assert_eq!(error.kind, ErrorKind::InvalidRequest, "{message}");
    }
    let coded = "{\"error\":{\"type\":\"invalid_request_error\",\"code\":\"context_length_exceeded\",\"message\":\"bad input\"}}";
    assert_eq!(classify(400, None, coded).kind, ErrorKind::ContextTooLong);
}

#[test]
fn a_redirect_status_points_at_the_base_url_or_proxy() {
    for status in [301, 302, 307, 308] {
        let error = classify(status, None, &json_error("moved", "go elsewhere"));
        assert_eq!((error.kind, error.status), (ErrorKind::Protocol, Some(status)));
        assert_eq!(error.message, REDIRECT_MESSAGE);
        assert!(error.message.contains("check the base URL or proxy"));
    }
}

#[test]
fn an_output_token_limit_message_is_not_context_too_long() {
    let message = "max_tokens: 100000 > 64000, which is the maximum allowed number of output tokens";
    let error = classify(400, None, &json_error("invalid_request_error", message));
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
}

#[test]
fn the_context_heuristic_applies_only_to_bad_request_statuses() {
    let body = json_error("overloaded_error", "context too long");
    assert_eq!(classify(529, None, &body).kind, ErrorKind::Overloaded);
    assert_eq!(classify(401, None, &body).kind, ErrorKind::Auth);
}

#[test]
fn the_message_falls_back_to_the_json_error_type() {
    let error = classify(400, None, "{\"error\":{\"type\":\"invalid_request_error\"}}");
    assert_eq!(error.message, "invalid_request_error");
}

#[test]
fn the_message_is_capped_at_200_chars() {
    let error = classify(400, None, &json_error("invalid_request_error", &"é".repeat(500)));
    assert_eq!(error.message.chars().count(), 200);
}

#[test]
fn a_body_that_is_not_json_never_reaches_the_message() {
    let echoed = fragments_token();
    let generic = classify(500, None, "").message;
    assert!(!generic.is_empty());
    for body in [
        format!("<html>upstream said Bearer {echoed}</html>"),
        format!("{{\"detail\":\"{echoed}\"}}"),
        format!("{{\"error\":\"{echoed}\"}}"),
        format!("{{\"error\":{{\"code\":\"{echoed}\"}}}}"),
        format!("{{\"error\":{{\"message\":17,\"type\":{{\"x\":\"{echoed}\"}}}}}}"),
        format!("[\"{echoed}\"]"),
    ] {
        for status in [400, 401, 429, 500, 529] {
            let error = classify(status, Some("1"), &body);
            assert!(!text_of(&error).contains(&echoed), "{status} {body}");
            assert_eq!(error.message, generic, "{status} {body}");
        }
    }
}

#[tokio::test]
async fn events_yield_each_event_across_chunk_boundaries() {
    let chunks = vec![
        (b"event: one\nda".to_vec(), Duration::ZERO),
        (b"ta: first\n\ndata: sec".to_vec(), Duration::ZERO),
        (b"ond\n\n".to_vec(), Duration::ZERO),
    ];
    let server = FixtureServer::start(vec![sse_response(chunks, false)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let collected: Vec<_> = Box::pin(events(response, &Timeouts::default())).collect().await;
    assert_eq!(
        collected,
        vec![
            Ok(SseEvent { event: Some("one".to_string()), data: "first".to_string() }),
            Ok(SseEvent { event: None, data: "second".to_string() }),
        ]
    );
}

#[tokio::test]
async fn invalid_utf8_in_the_body_ends_the_stream_with_a_protocol_error() {
    let chunks = vec![sse_chunk("fine"), (b"data: \xff\n\n".to_vec(), Duration::ZERO), sse_chunk("never")];
    let server = FixtureServer::start(vec![sse_response(chunks, false)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let collected: Vec<_> = Box::pin(events(response, &Timeouts::default())).collect().await;
    assert_eq!(collected.len(), 2);
    assert!(collected[0].is_ok());
    assert_eq!(collected[1].as_ref().unwrap_err().kind, ErrorKind::Protocol);
}

#[tokio::test]
async fn idle_timeout_fires_on_a_stalled_stream() {
    let server = FixtureServer::start(vec![sse_response(vec![sse_chunk("first")], true)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let started = Instant::now();
    let mut stream = Box::pin(events(response, &short_timeouts(150, 30_000)));
    assert!(stream.next().await.unwrap().is_ok());
    let error = stream.next().await.unwrap().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(started.elapsed() >= Duration::from_millis(150));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn idle_timeout_also_fires_through_the_client_read_timeout() {
    let server = FixtureServer::start(vec![sse_response(vec![sse_chunk("first")], true)]);
    let timeouts = short_timeouts(200, 30_000);
    let response = get(&server.base_url(), &timeouts, &fragments_token()).await;
    let mut stream = Box::pin(events(response, &Timeouts { idle: Duration::from_secs(30), ..timeouts }));
    assert!(stream.next().await.unwrap().is_ok());
    assert_eq!(stream.next().await.unwrap().unwrap_err().kind, ErrorKind::Timeout);
}

#[tokio::test]
async fn hard_cap_ends_a_slow_drip_stream() {
    let drip: Vec<_> = (0..200).map(|_| (b"data: x\n\n".to_vec(), Duration::from_millis(40))).collect();
    let server = FixtureServer::start(vec![sse_response(drip, false)]);
    let timeouts = short_timeouts(2_000, 500);
    let response = get(&server.base_url(), &timeouts, &fragments_token()).await;
    let started = Instant::now();
    let collected: Vec<_> = Box::pin(events(response, &timeouts)).collect().await;
    let (error, delivered) = collected.split_last().unwrap();
    assert_eq!(error.as_ref().unwrap_err().kind, ErrorKind::Timeout);
    assert!(!delivered.is_empty() && delivered.iter().all(Result::is_ok));
    assert!(delivered.len() < 20);
    assert!(started.elapsed() >= Duration::from_millis(500));
    assert!(started.elapsed() < Duration::from_secs(5));
}

async fn serve_truncated_chunked_body() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0u8; 4096];
        let _ = stream.read(&mut request).await.unwrap();
        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n";
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(b"9\r\ndata: a\n\n\r\n").await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
    });
    format!("http://{address}")
}

#[tokio::test]
async fn a_truncated_chunked_body_is_a_protocol_error() {
    let url = serve_truncated_chunked_body().await;
    let token = fragments_token();
    let response = get(&url, &Timeouts::default(), &token).await;
    let collected: Vec<_> = Box::pin(events(response, &Timeouts::default())).collect().await;
    assert_eq!(collected.len(), 2);
    assert_eq!(collected[0], Ok(SseEvent { event: None, data: "a".to_string() }));
    let error = collected[1].as_ref().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert!(!text_of(error).contains(&token));
    assert!(!text_of(error).contains("127.0.0.1"));
}

#[tokio::test]
async fn dropping_the_stream_closes_the_connection() {
    let server = FixtureServer::start(vec![sse_response(vec![sse_chunk("first")], true)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let mut stream = Box::pin(events(response, &Timeouts::default()));
    assert!(stream.next().await.unwrap().is_ok());
    assert_eq!(server.closed_connections(), 0);
    drop(stream);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.closed_connections() == 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(server.closed_connections(), 1);
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let redirect = Canned {
        status: 302,
        headers: vec![("location".to_string(), "http://127.0.0.1:9/elsewhere".to_string())],
        ..Canned::default()
    };
    let server = FixtureServer::start(vec![redirect]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn the_request_reaches_the_server_with_its_headers() {
    let server = FixtureServer::start(vec![sse_response(vec![], false)]);
    let token = fragments_token();
    let _ = get(&server.base_url(), &Timeouts::default(), &token).await;
    let requests = server.requests();
    assert_eq!(requests[0].path, "/stream");
    assert_eq!(requests[0].header("authorization"), Some(format!("Bearer {token}").as_str()));
}

#[tokio::test]
async fn an_error_response_is_classified_with_its_retry_after_header() {
    let throttled = Canned {
        status: 429,
        headers: vec![("retry-after".to_string(), "3".to_string())],
        chunks: vec![(json_error("rate_limit_error", "slow down").into_bytes(), Duration::ZERO)],
        hang_after: false,
    };
    let server = FixtureServer::start(vec![throttled]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let error = error_for_response(response).await;
    assert_eq!(error.kind, rate_limited(3));
    assert_eq!(error.status, Some(429));
    assert_eq!(error.message, "slow down");
}

#[tokio::test]
async fn a_huge_error_body_is_read_only_up_to_a_bound() {
    let huge = Canned {
        status: 500,
        chunks: vec![(vec![b'x'; 4 * 1024 * 1024], Duration::ZERO)],
        hang_after: true,
        ..Canned::default()
    };
    let server = FixtureServer::start(vec![huge]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let started = Instant::now();
    let error = error_for_response(response).await;
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.status, Some(500));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn the_authorization_header_never_appears_in_any_error_text() {
    let token = fragments_token();
    let echo = format!("echo Bearer {token}");
    let mut seen = Vec::new();

    let server = FixtureServer::start(vec![Canned {
        status: 401,
        chunks: vec![(echo.clone().into_bytes(), Duration::ZERO)],
        ..Canned::default()
    }]);
    seen.push(error_for_response(get(&server.base_url(), &Timeouts::default(), &token).await).await);

    let closed_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let refused = client(&Timeouts::default())
        .unwrap()
        .get(format!("http://127.0.0.1:{closed_port}/stream"))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .unwrap_err();
    seen.push(transport_error(&refused));

    let url = serve_truncated_chunked_body().await;
    let response = get(&url, &Timeouts::default(), &token).await;
    let collected: Vec<_> = Box::pin(events(response, &Timeouts::default())).collect().await;
    seen.extend(collected.into_iter().filter_map(Result::err));

    let server = FixtureServer::start(vec![sse_response(vec![], true)]);
    let response = get(&server.base_url(), &Timeouts::default(), &token).await;
    let collected: Vec<_> = Box::pin(events(response, &short_timeouts(100, 5_000))).collect().await;
    seen.extend(collected.into_iter().filter_map(Result::err));

    assert_eq!(seen.len(), 4);
    for error in &seen {
        let text = text_of(error);
        assert!(!text.contains(&token), "{text}");
        assert!(!text.contains("AAAA1234"), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
        assert!(!text.contains("/stream"), "{text}");
    }
    assert_eq!(seen[1].kind, ErrorKind::Network);
}

async fn collect_body(chunks: Vec<&[u8]>) -> Vec<Result<SseEvent, ProviderError>> {
    let chunks = chunks.into_iter().map(|bytes| (bytes.to_vec(), Duration::ZERO)).collect();
    let server = FixtureServer::start(vec![sse_response(chunks, false)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    Box::pin(events(response, &Timeouts::default())).collect().await
}

fn plain_event(data: &str) -> Result<SseEvent, ProviderError> {
    Ok(SseEvent { event: None, data: data.to_string() })
}

fn mid_event_error(result: &Result<SseEvent, ProviderError>) {
    let error = result.as_ref().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert_eq!(error.message, "the response stream ended in the middle of an event");
}

#[tokio::test]
async fn a_body_ending_after_a_data_line_without_a_blank_line_is_a_protocol_error() {
    let collected = collect_body(vec![b"data: one\n\n", b"data: a\n"]).await;
    assert_eq!(collected.len(), 2);
    assert_eq!(collected[0], plain_event("one"));
    mid_event_error(&collected[1]);
}

#[tokio::test]
async fn a_body_ending_exactly_after_a_blank_line_is_a_clean_end() {
    let collected = collect_body(vec![b"data: one\n\n", b"data: two\n\n"]).await;
    assert_eq!(collected, vec![plain_event("one"), plain_event("two")]);
}

#[tokio::test]
async fn a_body_ending_in_the_middle_of_a_line_is_a_protocol_error() {
    let collected = collect_body(vec![b"data: one\n\n", b"data: tw"]).await;
    assert_eq!(collected.len(), 2);
    mid_event_error(&collected[1]);
}

#[tokio::test]
async fn a_body_ending_after_an_event_name_alone_is_a_protocol_error() {
    let collected = collect_body(vec![b"event: ping\n"]).await;
    assert_eq!(collected.len(), 1);
    mid_event_error(&collected[0]);
}

#[tokio::test]
async fn a_trailing_comment_line_is_a_clean_end() {
    let collected = collect_body(vec![b"data: one\n\n", b": keep-alive\n"]).await;
    assert_eq!(collected, vec![plain_event("one")]);
    let collected = collect_body(vec![b"data: one\n\n: half a comm"]).await;
    assert_eq!(collected.len(), 2);
    mid_event_error(&collected[1]);
}

#[tokio::test]
async fn nothing_follows_the_mid_event_error() {
    let server = FixtureServer::start(vec![sse_response(vec![(b"data: a\n".to_vec(), Duration::ZERO)], false)]);
    let response = get(&server.base_url(), &Timeouts::default(), &fragments_token()).await;
    let mut stream = Box::pin(events(response, &Timeouts::default()));
    assert!(stream.next().await.unwrap().is_err());
    assert!(stream.next().await.is_none());
}

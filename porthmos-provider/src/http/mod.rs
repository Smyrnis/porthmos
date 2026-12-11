use std::collections::VecDeque;
use std::pin::Pin;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use serde_json::Value;
use tokio::time::{Instant, timeout};

use crate::{ErrorKind, ModelInfo, ProviderError, SseEvent, SseParser};

const RETRY_AFTER_CAP_SECONDS: u64 = 20;
const ERROR_BODY_LIMIT_BYTES: usize = 64 * 1024;
const GENERIC_ERROR_MESSAGE: &str = "the provider returned an error response";
pub(crate) const REDIRECT_MESSAGE: &str = "the provider answered with a redirect; check the base URL or proxy";
const MODELS_BODY_LIMIT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeouts {
    pub connect: Duration,
    pub idle: Duration,
    pub hard: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { connect: Duration::from_secs(15), idle: Duration::from_secs(60), hard: Duration::from_secs(300) }
    }
}

pub(crate) fn builder(timeouts: &Timeouts) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(timeouts.connect)
        .read_timeout(timeouts.idle)
        .redirect(reqwest::redirect::Policy::none())
}

pub fn client(timeouts: &Timeouts) -> Result<reqwest::Client, ProviderError> {
    builder(timeouts)
        .build()
        .map_err(|_| ProviderError::new(ErrorKind::Network, None, "the HTTP client could not be set up"))
}

fn parse_retry_after(value: &str) -> Option<Duration> {
    let value = value.trim();
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let seconds = value.parse::<u64>().unwrap_or(u64::MAX);
    Some(Duration::from_secs(seconds.min(RETRY_AFTER_CAP_SECONDS)))
}

const CONTEXT_LIMIT_CODES: [&str; 1] = ["context_length_exceeded"];

fn json_error(body: &str) -> Option<Value> {
    serde_json::from_str::<Value>(body).ok()?.get_mut("error").map(Value::take)
}

fn json_error_message(error: &Value) -> Option<String> {
    let text = error.get("message").and_then(Value::as_str).or_else(|| error.get("type").and_then(Value::as_str))?;
    (!text.is_empty()).then(|| text.to_string())
}

fn has_context_limit_code(error: &Value) -> bool {
    error.get("code").and_then(Value::as_str).is_some_and(|code| CONTEXT_LIMIT_CODES.contains(&code))
}

fn mentions_context_limit(message: &str) -> bool {
    let message = message.to_lowercase();
    message.contains("context length")
        || message.contains("context window")
        || message.contains("context size")
        || message.contains("too long")
        || (message.contains("maximum") && message.contains("token") && !message.contains("output"))
}

pub fn plan_kind(code: &str) -> Option<ErrorKind> {
    match code {
        "subscription_sharing_usage_limit_exceeded" => Some(ErrorKind::UsageLimit),
        "subscription_sharing_user_not_eligible" | "subscription_sharing_route_not_supported" => {
            Some(ErrorKind::NotEligible)
        }
        _ => code.starts_with("chatpass_v2_").then_some(ErrorKind::NotEligible),
    }
}

pub fn classify(status: u16, retry_after: Option<&str>, body: &str) -> ProviderError {
    if (300..400).contains(&status) {
        return ProviderError::new(ErrorKind::Protocol, Some(status), REDIRECT_MESSAGE);
    }
    let error = json_error(body);
    let message = error.as_ref().and_then(json_error_message);
    let context_limit =
        error.as_ref().is_some_and(has_context_limit_code) || message.as_deref().is_some_and(mentions_context_limit);
    let plan = error.as_ref().and_then(|error| error.get("code")).and_then(Value::as_str).and_then(plan_kind);
    let kind = plan.unwrap_or(match status {
        401 | 403 => ErrorKind::Auth,
        429 => ErrorKind::RateLimited { retry_after: retry_after.and_then(parse_retry_after) },
        503 | 529 => ErrorKind::Overloaded,
        408 | 504 => ErrorKind::Timeout,
        500..=599 => ErrorKind::Network,
        400 | 413 | 422 if context_limit => ErrorKind::ContextTooLong,
        400..=499 => ErrorKind::InvalidRequest,
        _ => ErrorKind::Protocol,
    });
    ProviderError::new(kind, Some(status), message.as_deref().unwrap_or(GENERIC_ERROR_MESSAGE))
}

pub fn transport_error(error: &reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::new(ErrorKind::Timeout, None, "the request to the provider timed out")
    } else {
        ProviderError::new(ErrorKind::Network, None, "the provider could not be reached")
    }
}

pub async fn error_for_response(response: reqwest::Response) -> ProviderError {
    error_with(response, str::to_string).await
}

async fn error_with(mut response: reqwest::Response, normal: fn(&str) -> String) -> ProviderError {
    let status = response.status().as_u16();
    let retry_after =
        response.headers().get(reqwest::header::RETRY_AFTER).and_then(|value| value.to_str().ok()).map(str::to_string);
    let mut body = Vec::new();
    while body.len() < ERROR_BODY_LIMIT_BYTES {
        match response.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            Ok(None) | Err(_) => break,
        }
    }
    body.truncate(ERROR_BODY_LIMIT_BYTES);
    classify(status, retry_after.as_deref(), &normal(&String::from_utf8_lossy(&body)))
}

pub(crate) trait Framing {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError>;

    fn is_mid_event(&self) -> bool;
}

impl Framing for SseParser {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, ProviderError> {
        SseParser::push(self, bytes)
    }

    fn is_mid_event(&self) -> bool {
        SseParser::is_mid_event(self)
    }
}

struct Streaming<S, F> {
    body: Pin<Box<S>>,
    parser: F,
    pending: VecDeque<SseEvent>,
    deadline: Instant,
    idle: Duration,
    finished: bool,
}

fn body_error(error: &reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::new(ErrorKind::Timeout, None, "the response stream timed out")
    } else {
        ProviderError::new(ErrorKind::Protocol, None, "the response stream ended unexpectedly")
    }
}

type Next<S, F> = Option<(Result<SseEvent, ProviderError>, Streaming<S, F>)>;

async fn next_event<S, B, F>(mut state: Streaming<S, F>) -> Next<S, F>
where
    S: Stream<Item = Result<B, reqwest::Error>>,
    B: AsRef<[u8]>,
    F: Framing,
{
    loop {
        if let Some(event) = state.pending.pop_front() {
            return Some((Ok(event), state));
        }
        if state.finished {
            return None;
        }
        let remaining = state.deadline.saturating_duration_since(Instant::now());
        let failure = if remaining.is_zero() {
            ProviderError::new(ErrorKind::Timeout, None, "the response exceeded its time limit")
        } else {
            match timeout(state.idle.min(remaining), state.body.next()).await {
                Err(_) if remaining <= state.idle => {
                    ProviderError::new(ErrorKind::Timeout, None, "the response exceeded its time limit")
                }
                Err(_) => ProviderError::new(ErrorKind::Timeout, None, "the response stream stalled"),
                Ok(None) if state.parser.is_mid_event() => {
                    ProviderError::new(ErrorKind::Protocol, None, "the response stream ended in the middle of an event")
                }
                Ok(None) => {
                    state.finished = true;
                    return None;
                }
                Ok(Some(Err(error))) => body_error(&error),
                Ok(Some(Ok(bytes))) => match state.parser.push(bytes.as_ref()) {
                    Ok(events) => {
                        state.pending.extend(events);
                        continue;
                    }
                    Err(error) => error,
                },
            }
        };
        state.finished = true;
        return Some((Err(failure), state));
    }
}

pub fn events(
    response: reqwest::Response, timeouts: &Timeouts,
) -> impl Stream<Item = Result<SseEvent, ProviderError>> + Send + use<> {
    framed_events(response, timeouts, SseParser::new())
}

pub(crate) fn framed_events<F: Framing + Send>(
    response: reqwest::Response, timeouts: &Timeouts, parser: F,
) -> impl Stream<Item = Result<SseEvent, ProviderError>> + Send + use<F> {
    let state = Streaming {
        body: Box::pin(response.bytes_stream()),
        parser,
        pending: VecDeque::new(),
        deadline: Instant::now() + timeouts.hard,
        idle: timeouts.idle,
        finished: false,
    };
    futures_util::stream::unfold(state, next_event)
}

pub(crate) fn over_time_limit() -> ProviderError {
    ProviderError::new(ErrorKind::Timeout, None, "the provider did not answer within the time limit")
}

pub(crate) async fn send_before(
    builder: reqwest::RequestBuilder, deadline: Instant,
) -> Result<(reqwest::Response, Duration), ProviderError> {
    send_with(builder, deadline, str::to_string).await
}

pub(crate) async fn send_with(
    builder: reqwest::RequestBuilder, deadline: Instant, normal: fn(&str) -> String,
) -> Result<(reqwest::Response, Duration), ProviderError> {
    let answered = tokio::time::timeout_at(deadline, async {
        let response = builder.send().await.map_err(|error| transport_error(&error))?;
        if response.status().is_success() { Ok(response) } else { Err(error_with(response, normal).await) }
    })
    .await
    .map_err(|_| over_time_limit())??;
    Ok((answered, deadline.saturating_duration_since(Instant::now())))
}

async fn read_capped(response: &mut reqwest::Response) -> Result<Vec<u8>, ProviderError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| transport_error(&error))? {
        body.extend_from_slice(&chunk);
        if body.len() > MODELS_BODY_LIMIT_BYTES {
            return Err(ProviderError::new(ErrorKind::Protocol, None, "the model list was too large"));
        }
    }
    Ok(body)
}

fn not_understood() -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, "the model list was not understood")
}

pub(crate) fn parse_models(listing: &Value) -> Result<Vec<ModelInfo>, ProviderError> {
    if let Some(plan) = listing["models"].as_array() {
        let listed = plan.iter().filter(|model| model["visibility"] == "list");
        return listed
            .map(|model| {
                Ok(ModelInfo {
                    id: model["slug"].as_str().ok_or_else(not_understood)?.to_string(),
                    display_name: model["display_name"].as_str().map(str::to_string),
                    ..ModelInfo::default()
                })
            })
            .collect();
    }
    listing["data"]
        .as_array()
        .ok_or_else(not_understood)?
        .iter()
        .map(|model| {
            Ok(ModelInfo {
                id: model["id"].as_str().ok_or_else(not_understood)?.to_string(),
                display_name: model["display_name"].as_str().map(str::to_string),
                ..ModelInfo::default()
            })
        })
        .collect()
}

pub(crate) async fn json_of(mut response: reqwest::Response, deadline: Instant) -> Result<Value, ProviderError> {
    let body = tokio::time::timeout_at(deadline, read_capped(&mut response)).await.map_err(|_| over_time_limit())??;
    serde_json::from_slice(&body).map_err(|_| not_understood())
}

pub(crate) async fn fetch_models(
    builder: reqwest::RequestBuilder, deadline: Instant,
) -> Result<Vec<ModelInfo>, ProviderError> {
    let (response, _) = send_before(builder, deadline).await?;
    parse_models(&json_of(response, deadline).await?)
}

#[cfg(test)]
mod tests;

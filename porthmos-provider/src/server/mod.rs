use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use tokio::time::Instant;
use zeroize::Zeroizing;

use crate::endpoint::client_for;
use crate::http::{Framing, framed_events, json_of, send_with};
use crate::mapping::{EventMapper, turn_events};
use crate::secret::scrub;
use crate::{Block, Endpoint, ErrorKind, Message, ProviderError, Secret, Timeouts, TurnStream};

const BYTES_PER_TOKEN: u64 = 3;
const LOOKUP_LIMIT: Duration = Duration::from_secs(30);

pub(crate) struct Server {
    endpoint: Endpoint,
    key: Option<Secret>,
    timeouts: Timeouts,
    http: reqwest::Client,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Server").field("endpoint", &self.endpoint).finish_non_exhaustive()
    }
}

fn without_key(error: ProviderError, key: Option<&Secret>) -> ProviderError {
    match key {
        Some(key) => scrub(error, key),
        None => error,
    }
}

impl Server {
    pub(crate) fn new(endpoint: Endpoint, key: Option<Secret>, timeouts: Timeouts) -> Result<Self, ProviderError> {
        let http = client_for(&endpoint.address, &timeouts)?;
        let key = key.filter(|key| !key.expose().is_empty());
        Ok(Self { endpoint, key, timeouts, http })
    }

    pub(crate) fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub(crate) fn deadline(&self) -> Instant {
        Instant::now() + self.timeouts.hard.min(LOOKUP_LIMIT)
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, ProviderError> {
        let builder = self.http.request(method, self.endpoint.address.join(path));
        let Some(key) = &self.key else {
            return Ok(builder);
        };
        let bearer = Zeroizing::new(format!("Bearer {}", key.expose()));
        let mut value = HeaderValue::from_str(&bearer).map_err(|_| {
            ProviderError::new(ErrorKind::InvalidRequest, None, "the key contains characters that cannot be sent")
        })?;
        value.set_sensitive(true);
        Ok(builder.header(AUTHORIZATION, value))
    }

    pub(crate) async fn json(&self, builder: RequestBuilder, deadline: Instant) -> Result<Value, ProviderError> {
        let sent = async { json_of(send_with(builder, deadline, plain_error).await?.0, deadline).await };
        sent.await.map_err(|error| without_key(error, self.key.as_ref()))
    }

    pub(crate) async fn stream<F, M>(
        &self, builder: RequestBuilder, framing: F, mapper: M,
    ) -> Result<TurnStream, ProviderError>
    where
        F: Framing + Send + 'static,
        M: EventMapper + 'static,
    {
        let sent = send_with(builder, Instant::now() + self.timeouts.hard, plain_error).await;
        let (response, remaining) = sent.map_err(|error| without_key(error, self.key.as_ref()))?;
        let budget = Timeouts { hard: remaining, ..self.timeouts.clone() };
        let key = self.key.clone();
        let stream = turn_events(framed_events(response, &budget, framing), mapper)
            .map(move |item| item.map_err(|error| without_key(error, key.as_ref())));
        Ok(Box::pin(stream))
    }
}

fn plain_error(body: &str) -> String {
    let text = serde_json::from_str::<Value>(body).ok().and_then(|body| body["error"].as_str().map(str::to_string));
    match text {
        Some(message) => json!({"error": {"message": message}}).to_string(),
        None => body.to_string(),
    }
}

pub(crate) fn protocol(message: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Protocol, None, message)
}

pub(crate) fn stream_error(error: &Value) -> ProviderError {
    let message = error.as_str().or_else(|| error["message"].as_str()).unwrap_or("the server reported an error");
    let classified = crate::classify(400, None, &json!({"error": {"message": message}}).to_string());
    ProviderError::new(classified.kind, None, message)
}

pub(crate) fn calls_so_far(messages: &[Message]) -> usize {
    messages.iter().flat_map(|message| &message.content).filter(|block| matches!(block, Block::ToolUse { .. })).count()
}

pub(crate) fn fits_context(body: &str, max_output_tokens: u32, context_window: u64) -> Result<(), ProviderError> {
    let estimate = (body.len() as u64 / BYTES_PER_TOKEN).saturating_add(max_output_tokens.into());
    if estimate <= context_window {
        return Ok(());
    }
    let message = format!("the conversation does not fit a context of {context_window} tokens");
    Err(ProviderError::new(ErrorKind::ContextTooLong, None, message))
}

#[cfg(test)]
mod tests;

use std::time::Duration;

use porthmos_provider::{ErrorKind, ProviderError};

const MAX_RETRIES: u32 = 2;
const BACKOFF_CAP: Duration = Duration::from_secs(20);

pub fn backoff(attempt: u32, retry_after: Option<Duration>) -> Duration {
    retry_after.unwrap_or_else(|| Duration::from_secs(1).saturating_mul(2u32.saturating_pow(attempt))).min(BACKOFF_CAP)
}

pub fn retry_delay(error: &ProviderError, attempt: u32) -> Option<Duration> {
    if attempt >= MAX_RETRIES {
        return None;
    }
    match error.kind {
        ErrorKind::RateLimited { retry_after } => Some(backoff(attempt, retry_after)),
        ErrorKind::Overloaded => Some(backoff(attempt, None)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

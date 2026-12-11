use std::fmt;
use std::time::Duration;

const MESSAGE_CAP_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Auth,
    RateLimited { retry_after: Option<Duration> },
    UsageLimit,
    NotEligible,
    Overloaded,
    InvalidRequest,
    ContextTooLong,
    Network,
    Timeout,
    Protocol,
    Cancelled,
    Blocked,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Auth => "authentication failed",
            Self::RateLimited { .. } => "rate limited",
            Self::UsageLimit => "usage limit reached",
            Self::NotEligible => "not eligible",
            Self::Overloaded => "provider overloaded",
            Self::InvalidRequest => "invalid request",
            Self::ContextTooLong => "context too long",
            Self::Network => "network error",
            Self::Timeout => "timeout",
            Self::Protocol => "protocol error",
            Self::Cancelled => "cancelled",
            Self::Blocked => "blocked",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub status: Option<u16>,
    pub message: String,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, status: Option<u16>, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if let Some((end, _)) = message.char_indices().nth(MESSAGE_CAP_CHARS) {
            message.truncate(end);
        }
        Self { kind, status, message }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A reply with a status means the service was reached: it is the service that failed.
        match (&self.kind, self.status) {
            (ErrorKind::Network, Some(_)) => write!(formatter, "the service failed")?,
            _ => write!(formatter, "{}", self.kind)?,
        }
        if let Some(status) = self.status {
            write!(formatter, " (status {status})")?;
        }
        if !self.message.is_empty() {
            write!(formatter, ": {}", self.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ProviderError {}

#[cfg(test)]
mod tests;

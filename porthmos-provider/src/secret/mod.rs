use async_trait::async_trait;
use zeroize::Zeroizing;

use crate::ProviderError;

pub(crate) const REDACTED: &str = "[redacted]";
const MIN_LEAKED_PREFIX_BYTES: usize = 4;

#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(<redacted>)")
    }
}

#[async_trait]
pub trait TokenSource: Send + Sync {
    async fn bearer(&self) -> Result<Secret, ProviderError>;

    async fn rejected(&self) {}
}

#[derive(Debug, Clone)]
pub struct StaticKey(Secret);

impl StaticKey {
    pub fn new(secret: Secret) -> Self {
        Self(secret)
    }
}

#[async_trait]
impl TokenSource for StaticKey {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        Ok(self.0.clone())
    }
}

fn leaked_prefix_start(message: &str, secret: &str) -> Option<usize> {
    message
        .char_indices()
        .map(|(start, _)| start)
        .find(|&start| message.len() - start >= MIN_LEAKED_PREFIX_BYTES && secret.starts_with(&message[start..]))
}

pub(crate) fn scrub(error: ProviderError, secret: &Secret) -> ProviderError {
    let secret = secret.expose();
    if secret.is_empty() {
        return error;
    }
    let mut message = error.message.replace(secret, REDACTED);
    if let Some(start) = leaked_prefix_start(&message, secret) {
        message.truncate(start);
        message.push_str(REDACTED);
    }
    ProviderError::new(error.kind, error.status, message)
}

#[cfg(test)]
mod tests;

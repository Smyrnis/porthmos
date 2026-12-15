//! GitHub OAuth device flow: only a client id, no secret.

use std::time::Duration;

use reqwest::Url;
use reqwest::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
use serde_json::Value;
use tokio::time::{Instant, sleep};

use crate::{Secret, SignInError, Timeouts, client};

const MAX_REPLY_BYTES: usize = 64 * 1024;
const SLOW_DOWN: Duration = Duration::from_secs(5);
const DEFAULT_INTERVAL_SECONDS: u64 = 5;
const DEFAULT_LIFETIME_SECONDS: u64 = 900;
const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

#[derive(Debug, Clone)]
pub struct CopilotEndpoints {
    pub device_code: String,
    pub token: String,
}

impl Default for CopilotEndpoints {
    fn default() -> Self {
        Self {
            device_code: "https://github.com/login/device/code".to_string(),
            token: "https://github.com/login/oauth/access_token".to_string(),
        }
    }
}

pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    device_code: Secret,
    interval: Duration,
    expires: Instant,
}

impl std::fmt::Debug for DeviceCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeviceCode(<redacted>)")
    }
}

async fn post(url: &str, form: &[(&str, &str)]) -> Result<Value, SignInError> {
    let body = Url::parse_with_params("http://form.invalid", form).map_err(|_| SignInError::Incomplete)?;
    let http = client(&Timeouts::default()).map_err(|_| SignInError::Network)?;
    let mut reply = http
        .post(url)
        .header(ACCEPT, "application/json")
        .header(USER_AGENT, "Porthmos")
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body.query().unwrap_or_default().to_string())
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| SignInError::Network)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| SignInError::Network)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_REPLY_BYTES {
            return Err(SignInError::Incomplete);
        }
    }
    serde_json::from_slice(&bytes).map_err(|_| SignInError::Incomplete)
}

/// The address is shown and opened in a browser, so only GitHub's own is accepted.
fn on_github(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some("github.com"))
}

pub async fn begin_device_sign_in(
    endpoints: &CopilotEndpoints, client_id: &str, scope: &str,
) -> Result<DeviceCode, SignInError> {
    let reply = post(&endpoints.device_code, &[("client_id", client_id), ("scope", scope)]).await?;
    let text = |name: &str| reply[name].as_str().filter(|text| !text.is_empty()).map(str::to_string);
    let (Some(device_code), Some(user_code), Some(verification_uri)) =
        (text("device_code"), text("user_code"), text("verification_uri"))
    else {
        return Err(failure(&reply));
    };
    if !on_github(&verification_uri) || !user_code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(SignInError::Incomplete);
    }
    let lifetime = reply["expires_in"].as_u64().unwrap_or(DEFAULT_LIFETIME_SECONDS);
    Ok(DeviceCode {
        user_code,
        verification_uri,
        device_code: Secret::new(device_code),
        interval: Duration::from_secs(reply["interval"].as_u64().unwrap_or(DEFAULT_INTERVAL_SECONDS)),
        expires: Instant::now() + Duration::from_secs(lifetime.min(DEFAULT_LIFETIME_SECONDS)),
    })
}

fn failure(reply: &Value) -> SignInError {
    match reply["error"].as_str() {
        Some("access_denied") => SignInError::Denied,
        Some("expired_token") => SignInError::TimedOut,
        Some(code) if code.len() <= 64 && code.chars().all(|c| c.is_ascii_lowercase() || c == '_') => {
            SignInError::Rejected(code.to_string())
        }
        _ => SignInError::Incomplete,
    }
}

/// How long to wait before asking again, for the two answers that mean "not yet".
fn wait_after(error: &str, interval: Duration) -> Result<Duration, ()> {
    match error {
        "authorization_pending" => Ok(interval),
        "slow_down" => Ok(interval + SLOW_DOWN),
        _ => Err(()),
    }
}

pub async fn finish_device_sign_in(
    endpoints: &CopilotEndpoints, client_id: &str, code: &DeviceCode,
) -> Result<Secret, SignInError> {
    let mut interval = code.interval;
    loop {
        if Instant::now() >= code.expires {
            return Err(SignInError::TimedOut);
        }
        sleep(interval).await;
        let form = [("client_id", client_id), ("device_code", code.device_code.expose()), ("grant_type", GRANT)];
        let reply = post(&endpoints.token, &form).await?;
        if let Some(token) = reply["access_token"].as_str().filter(|token| !token.is_empty()) {
            return Ok(Secret::new(token.to_string()));
        }
        interval = wait_after(reply["error"].as_str().unwrap_or_default(), interval).map_err(|()| failure(&reply))?;
    }
}

#[cfg(test)]
#[path = "signin_tests.rs"]
mod tests;

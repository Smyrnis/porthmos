use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use reqwest::Url;
use reqwest::header::CONTENT_TYPE;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};
use zeroize::Zeroizing;

use crate::{ErrorKind, ProviderError, Secret, Timeouts, TokenSource, client};

pub const CHATGPT_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const REGISTRATION_CLIENT: &str = "dynamic_agent_client";
const APP_NAME: &str = "Porthmos";
const CALLBACK_PATH: &str = "/auth/callback";
const CALLBACK_REPLY: &str = "Porthmos received the answer. You can close this tab and return to it.";
const MAX_REQUEST_BYTES: usize = 8 * 1024;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const BROWSER_TIMEOUT: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const MAX_VISITS: usize = 16;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const REFRESH_MARGIN: Duration = Duration::from_secs(60);
const DEFAULT_LIFETIME_SECONDS: u64 = 3600;
const DEAD_REFRESH_CODES: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

#[derive(Debug, Clone)]
pub struct ChatGptEndpoints {
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
}

impl Default for ChatGptEndpoints {
    fn default() -> Self {
        Self {
            authorize: "https://auth.openai.com/api/accounts/authorize".to_string(),
            token: "https://auth.openai.com/api/accounts/oauth/token".to_string(),
            revoke: "https://auth.openai.com/api/accounts/oauth/revoke".to_string(),
            api: "https://api.openai.com".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Registration {
    pub host_id: String,
    pub client_id: Option<String>,
    pub refresh_token: Option<Secret>,
}

impl Registration {
    pub fn parse(text: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(text).ok()?;
        let field = |name: &str| saved[name].as_str().filter(|text| !text.is_empty()).map(str::to_string);
        Some(Self {
            host_id: field("host_id")?,
            client_id: field("client_id"),
            refresh_token: field("refresh_token").map(Secret::new),
        })
    }

    pub fn to_json(&self) -> Zeroizing<String> {
        let refresh = self.refresh_token.as_ref().map(Secret::expose);
        Zeroizing::new(
            json!({"host_id": self.host_id, "client_id": self.client_id, "refresh_token": refresh}).to_string(),
        )
    }
}

#[async_trait]
pub trait RegistrationStore: Send + Sync {
    async fn load(&self) -> Option<Registration>;
    async fn save(&self, registration: &Registration);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInError {
    Denied,
    PlanNotAllowed,
    TimedOut,
    Incomplete,
    Rejected(String),
    Network,
}

pub struct PendingSignIn {
    listener: TcpListener,
    url: String,
    state: String,
    verifier: Zeroizing<String>,
    redirect: String,
    registration: Registration,
}

impl std::fmt::Debug for PendingSignIn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PendingSignIn(<redacted>)")
    }
}

impl PendingSignIn {
    pub fn url(&self) -> &str {
        &self.url
    }
}

struct Access {
    token: Secret,
    expires: Instant,
}

pub struct ChatGptAccount {
    endpoints: ChatGptEndpoints,
    store: Arc<dyn RegistrationStore>,
    http: reqwest::Client,
    access: Mutex<Option<Access>>,
}

fn random_bytes<const N: usize>() -> Result<[u8; N], SignInError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| SignInError::Incomplete)?;
    Ok(bytes)
}

fn random_token() -> Result<String, SignInError> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<32>()?))
}

fn new_host_id() -> Result<String, SignInError> {
    let mut bytes = random_bytes::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("urn:uuid:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

fn error_code(body: &str) -> Option<String> {
    let reply: Value = serde_json::from_str(body).ok()?;
    let error = &reply["error"];
    error.as_str().or_else(|| error["code"].as_str()).map(str::to_string)
}

fn is_code(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

fn query_of(target: &str) -> Option<Vec<(String, String)>> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    (url.path() == CALLBACK_PATH).then(|| url.query_pairs().into_owned().collect())
}

fn found<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

async fn request_target(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(2).any(|pair| pair == b"\r\n") && request.len() < MAX_REQUEST_BYTES {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        request.extend_from_slice(&chunk[..read]);
    }
    let line = request.split(|&byte| byte == b'\r').next()?;
    let mut parts = std::str::from_utf8(line).ok()?.split(' ');
    (parts.next()? == "GET").then(|| parts.next().map(str::to_string))?
}

async fn reply(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn visit(mut stream: TcpStream, state: &str) -> Option<Vec<(String, String)>> {
    let target = timeout(BROWSER_TIMEOUT, request_target(&mut stream)).await.ok()??;
    let query = query_of(&target).filter(|query| found(query, "state") == Some(state));
    match &query {
        Some(_) => reply(&mut stream, "200 OK", CALLBACK_REPLY).await,
        None => reply(&mut stream, "404 Not Found", "").await,
    }
    query
}

async fn callback(listener: &TcpListener, state: &str) -> Vec<(String, String)> {
    let mut visits = FuturesUnordered::new();
    loop {
        tokio::select! {
            accepted = listener.accept(), if visits.len() < MAX_VISITS => match accepted {
                Ok((stream, _)) => visits.push(visit(stream, state)),
                Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
            },
            Some(answer) = visits.next() => {
                if let Some(query) = answer {
                    return query;
                }
            }
        }
    }
}

impl ChatGptAccount {
    pub fn new(endpoints: ChatGptEndpoints, store: Arc<dyn RegistrationStore>) -> Result<Self, ProviderError> {
        let http = client(&Timeouts::default())?;
        Ok(Self { endpoints, store, http, access: Mutex::new(None) })
    }

    pub fn api_base(&self) -> &str {
        &self.endpoints.api
    }

    pub async fn signed_in(&self) -> bool {
        self.store.load().await.is_some_and(|saved| saved.refresh_token.is_some())
    }

    pub async fn begin_sign_in(&self) -> Result<PendingSignIn, SignInError> {
        let registration = match self.store.load().await {
            Some(saved) => saved,
            None => Registration { host_id: new_host_id()?, client_id: None, refresh_token: None },
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| SignInError::Network)?;
        let port = listener.local_addr().map_err(|_| SignInError::Network)?.port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
        let (state, nonce, verifier) = (random_token()?, random_token()?, Zeroizing::new(random_token()?));
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut query = vec![
            ("client_id", registration.client_id.as_deref().unwrap_or(REGISTRATION_CLIENT)),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("scope", SCOPE),
            ("resource", RESOURCE),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("ext_agent_host_id", &registration.host_id),
        ];
        if registration.client_id.is_none() {
            query.push(("agent_name_hint", APP_NAME));
        }
        let url = Url::parse_with_params(&self.endpoints.authorize, query).map_err(|_| SignInError::Network)?;
        Ok(PendingSignIn { listener, url: url.into(), state, verifier, redirect, registration })
    }

    pub async fn finish_sign_in(&self, pending: PendingSignIn, wait: Duration) -> Result<(), SignInError> {
        let PendingSignIn { listener, state, verifier, redirect, registration: started, .. } = pending;
        let Ok(query) = timeout(wait, callback(&listener, &state)).await else {
            self.forget_client_while_signed_out().await;
            return Err(SignInError::TimedOut);
        };
        if let Some(error) = found(&query, "error") {
            return Err(match error {
                "access_denied" => SignInError::Denied,
                other if is_code(other) => SignInError::Rejected(other.to_string()),
                _ => SignInError::Rejected("unknown_error".to_string()),
            });
        }
        let code = found(&query, "code").ok_or(SignInError::Incomplete)?;
        let issued = found(&query, "client_id").filter(|id| *id != REGISTRATION_CLIENT);

        let mut access = self.access.lock().await;
        let mut registration = self.store.load().await.unwrap_or(started);
        let signed_in = registration.refresh_token.is_some();
        let client_id = match (&registration.client_id, issued) {
            (Some(saved), Some(issued)) if saved != issued && signed_in => return Err(SignInError::Incomplete),
            (_, Some(issued)) => issued.to_string(),
            (Some(saved), None) => saved.clone(),
            (None, None) => return Err(SignInError::Incomplete),
        };
        registration.client_id = Some(client_id.clone());
        self.store.save(&registration).await;

        let (status, body) = self
            .post(
                &self.endpoints.token,
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", &client_id),
                    ("code", code),
                    ("code_verifier", &verifier),
                    ("redirect_uri", &redirect),
                    ("resource", RESOURCE),
                ],
            )
            .await
            .map_err(|_| SignInError::Network)?;
        if status != 200 {
            let code = error_code(&body).filter(|code| is_code(code));
            if code.as_deref() == Some("invalid_client") && !signed_in {
                registration.client_id = None;
                self.store.save(&registration).await;
            }
            return Err(SignInError::Rejected(code.unwrap_or_else(|| format!("HTTP {status}"))));
        }
        let reply: Value = serde_json::from_str(&body).map_err(|_| SignInError::Incomplete)?;
        let scopes = reply["scope"].as_str().unwrap_or_default();
        if !scopes.split_whitespace().any(|scope| scope == PLAN_SCOPE) {
            if let (Some(unusable), false) = (reply["refresh_token"].as_str(), signed_in) {
                let _ = self.revoke(&client_id, unusable).await;
            }
            return Err(SignInError::PlanNotAllowed);
        }
        let refresh = reply["refresh_token"].as_str().ok_or(SignInError::Incomplete)?;
        registration.refresh_token = Some(Secret::new(refresh.to_string()));
        *access = Some(access_in(&reply).ok_or(SignInError::Incomplete)?);
        self.store.save(&registration).await;
        Ok(())
    }

    async fn forget_client_while_signed_out(&self) {
        let _access = self.access.lock().await;
        let Some(mut registration) = self.store.load().await else {
            return;
        };
        if registration.refresh_token.is_none() && registration.client_id.take().is_some() {
            self.store.save(&registration).await;
        }
    }

    async fn revoke(&self, client_id: &str, refresh: &str) -> Result<(), ProviderError> {
        let form = [("token", refresh), ("token_type_hint", "refresh_token"), ("client_id", client_id)];
        let (status, _) = self.post(&self.endpoints.revoke, &form).await?;
        if status == 200 {
            return Ok(());
        }
        Err(ProviderError::new(ErrorKind::Network, Some(status), "the sign-out was not confirmed"))
    }

    pub async fn sign_out(&self) -> Result<(), ProviderError> {
        let mut access = self.access.lock().await;
        *access = None;
        let Some(mut registration) = self.store.load().await else {
            return Ok(());
        };
        let Some(refresh) = registration.refresh_token.take() else {
            return Ok(());
        };
        self.store.save(&registration).await;
        self.revoke(registration.client_id.as_deref().unwrap_or_default(), refresh.expose()).await
    }

    async fn post(&self, url: &str, form: &[(&str, &str)]) -> Result<(u16, Zeroizing<String>), ProviderError> {
        let unreachable = || ProviderError::new(ErrorKind::Network, None, "the sign-in server could not be reached");
        let encoded = Url::parse_with_params("http://form", form).map_err(|_| unreachable())?;
        let body = Zeroizing::new(encoded.query().unwrap_or_default().to_string());
        let mut response = self
            .http
            .post(url)
            .timeout(REQUEST_TIMEOUT)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| unreachable())?;
        let status = response.status().as_u16();
        let mut reply = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unreachable())? {
            reply.extend_from_slice(&chunk);
            if reply.len() > MAX_REPLY_BYTES {
                return Err(unreachable());
            }
        }
        Ok((status, Zeroizing::new(String::from_utf8_lossy(&reply).into_owned())))
    }
}

fn access_in(reply: &Value) -> Option<Access> {
    let lifetime = reply["expires_in"].as_u64().unwrap_or(DEFAULT_LIFETIME_SECONDS);
    let token = Secret::new(reply["access_token"].as_str()?.to_string());
    Some(Access { token, expires: Instant::now() + Duration::from_secs(lifetime.min(86_400)) })
}

fn sign_in_again() -> ProviderError {
    ProviderError::new(ErrorKind::Auth, None, "sign in with ChatGPT again")
}

#[async_trait]
impl TokenSource for ChatGptAccount {
    async fn bearer(&self) -> Result<Secret, ProviderError> {
        let mut access = self.access.lock().await;
        if let Some(current) = access.as_ref().filter(|current| current.expires > Instant::now() + REFRESH_MARGIN) {
            return Ok(current.token.clone());
        }
        let mut registration = self.store.load().await.ok_or_else(sign_in_again)?;
        let refresh = registration.refresh_token.clone().ok_or_else(sign_in_again)?;
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", registration.client_id.as_deref().unwrap_or_default()),
            ("refresh_token", refresh.expose()),
            ("resource", RESOURCE),
        ];
        let (status, body) = self.post(&self.endpoints.token, &form).await?;
        if status != 200 {
            if error_code(&body).is_some_and(|code| DEAD_REFRESH_CODES.contains(&code.as_str())) {
                *access = None;
                let latest = self.store.load().await.and_then(|saved| saved.refresh_token);
                if latest.is_some_and(|latest| latest.expose() != refresh.expose()) {
                    let renewed_elsewhere = "the sign-in was renewed elsewhere";
                    return Err(ProviderError::new(ErrorKind::Overloaded, Some(status), renewed_elsewhere));
                }
                registration.refresh_token = None;
                self.store.save(&registration).await;
                return Err(sign_in_again());
            }
            let kind = if status >= 500 { ErrorKind::Overloaded } else { ErrorKind::Auth };
            return Err(ProviderError::new(kind, Some(status), "the sign-in could not be renewed"));
        }
        let not_understood = || ProviderError::new(ErrorKind::Protocol, None, "the sign-in reply was not understood");
        let reply: Value = serde_json::from_str(&body).map_err(|_| not_understood())?;
        let renewed = access_in(&reply).ok_or_else(not_understood)?;
        if let Some(rotated) = reply["refresh_token"].as_str() {
            registration.refresh_token = Some(Secret::new(rotated.to_string()));
            self.store.save(&registration).await;
        }
        let token = renewed.token.clone();
        *access = Some(renewed);
        Ok(token)
    }

    async fn rejected(&self) {
        *self.access.lock().await = None;
    }
}

#[cfg(test)]
mod tests;

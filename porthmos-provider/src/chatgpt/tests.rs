use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::testing::server::{Canned, FixtureServer, RecordedRequest};
use crate::{ErrorKind, Secret, TokenSource};

const WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Memory(Mutex<Option<Registration>>);

#[async_trait]
impl RegistrationStore for Memory {
    async fn load(&self) -> Option<Registration> {
        self.0.lock().unwrap().clone()
    }

    async fn save(&self, registration: &Registration) {
        *self.0.lock().unwrap() = Some(registration.clone());
    }
}

impl Memory {
    fn holding(refresh: Option<&str>) -> Arc<Memory> {
        let registration = Registration {
            host_id: "urn:uuid:host".to_string(),
            client_id: Some("oaiapp_saved".to_string()),
            refresh_token: refresh.map(|token| Secret::new(token.to_string())),
        };
        Arc::new(Memory(Mutex::new(Some(registration))))
    }

    fn client_id(&self) -> Option<String> {
        self.0.lock().unwrap().as_ref().and_then(|saved| saved.client_id.clone())
    }

    fn refresh(&self) -> Option<String> {
        let saved = self.0.lock().unwrap();
        saved.as_ref().and_then(|saved| saved.refresh_token.as_ref().map(|token| token.expose().to_string()))
    }
}

fn answer(status: u16, body: &str) -> Canned {
    Canned {
        status,
        headers: vec![("content-type".to_string(), "application/json".to_string())],
        chunks: vec![(body.as_bytes().to_vec(), Duration::ZERO)],
        hang_after: false,
    }
}

fn granted(access: &str, refresh: &str) -> Canned {
    let body = format!(
        r#"{{"access_token":"{access}","refresh_token":"{refresh}","expires_in":3600,
        "scope":"openid offline_access chatgpt.tokens.use.direct resource.invoke"}}"#
    );
    answer(200, &body)
}

fn account(server: &FixtureServer, store: Arc<Memory>) -> ChatGptAccount {
    let base = server.base_url();
    let endpoints = ChatGptEndpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: base,
    };
    ChatGptAccount::new(endpoints, store).unwrap()
}

fn pairs(url: &str) -> Vec<(String, String)> {
    Url::parse(url).unwrap().query_pairs().into_owned().collect()
}

fn value(url: &str, name: &str) -> Option<String> {
    pairs(url).into_iter().find(|(key, _)| key == name).map(|(_, value)| value)
}

fn form(recorded: &RecordedRequest, name: &str) -> Option<String> {
    value(&format!("http://form/?{}", String::from_utf8_lossy(&recorded.body)), name)
}

async fn visit(redirect: &str, query: &str) -> String {
    let url = Url::parse(redirect).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).await.unwrap();
    let request = format!("GET {}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", url.path());
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    reply
}

async fn sign_in(account: &ChatGptAccount, callback: &str) -> (String, Result<(), SignInError>) {
    let pending = account.begin_sign_in().await.unwrap();
    let url = pending.url().to_string();
    let redirect = value(&url, "redirect_uri").unwrap();
    let query = format!("{callback}&state={}", value(&url, "state").unwrap());
    let (outcome, _) = tokio::join!(account.finish_sign_in(pending, WAIT), visit(&redirect, &query));
    (url, outcome)
}

#[tokio::test]
async fn a_first_sign_in_registers_exchanges_the_code_and_keeps_what_was_issued() {
    let server = FixtureServer::start(vec![granted("access-1", "refresh-1")]);
    let store = Arc::new(Memory::default());
    let account = account(&server, store.clone());

    let (url, outcome) = sign_in(&account, "code=the-code&client_id=oaiapp_new").await;

    assert_eq!(outcome, Ok(()));
    assert_eq!(value(&url, "client_id").as_deref(), Some("dynamic_agent_client"));
    assert_eq!(value(&url, "agent_name_hint").as_deref(), Some("Porthmos"));
    assert_eq!(
        value(&url, "scope").as_deref(),
        Some("openid profile email offline_access resource.invoke chatgpt.tokens.use.direct")
    );
    assert_eq!(value(&url, "resource").as_deref(), Some("https://api.openai.com/v1"));
    assert_eq!(value(&url, "response_type").as_deref(), Some("code"));
    assert_eq!(value(&url, "code_challenge_method").as_deref(), Some("S256"));
    assert!(value(&url, "ext_agent_host_id").unwrap().starts_with("urn:uuid:"));
    let redirect = value(&url, "redirect_uri").unwrap();
    assert!(redirect.starts_with("http://127.0.0.1:") && redirect.ends_with("/auth/callback"), "{redirect}");

    let exchange = &server.requests()[0];
    assert_eq!(exchange.path, "/token");
    assert_eq!(exchange.header("content-type"), Some("application/x-www-form-urlencoded"));
    assert_eq!(form(exchange, "grant_type").as_deref(), Some("authorization_code"));
    assert_eq!(form(exchange, "client_id").as_deref(), Some("oaiapp_new"));
    assert_eq!(form(exchange, "code").as_deref(), Some("the-code"));
    assert_eq!(form(exchange, "redirect_uri"), Some(redirect));
    assert_eq!(form(exchange, "resource").as_deref(), Some("https://api.openai.com/v1"));
    let verifier = form(exchange, "code_verifier").unwrap();
    assert!((43..=128).contains(&verifier.len()));
    assert_eq!(value(&url, "code_challenge"), Some(URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))));

    assert_eq!(store.client_id().as_deref(), Some("oaiapp_new"));
    assert_eq!(store.refresh().as_deref(), Some("refresh-1"));
    assert!(account.signed_in().await);
    assert_eq!(account.bearer().await.unwrap().expose(), "access-1");
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn a_later_sign_in_reuses_the_registration_without_naming_the_app_again() {
    let server = FixtureServer::start(vec![granted("access-1", "refresh-1")]);
    let store = Memory::holding(None);

    let (url, outcome) = sign_in(&account(&server, store.clone()), "code=c").await;

    assert_eq!(outcome, Ok(()));
    assert_eq!(value(&url, "client_id").as_deref(), Some("oaiapp_saved"));
    assert_eq!(value(&url, "ext_agent_host_id").as_deref(), Some("urn:uuid:host"));
    assert_eq!(value(&url, "agent_name_hint"), None);
    assert_eq!(form(&server.requests()[0], "client_id").as_deref(), Some("oaiapp_saved"));
}

#[tokio::test]
async fn a_callback_with_the_wrong_state_or_path_is_ignored() {
    let server = FixtureServer::start(vec![granted("access-1", "refresh-1")]);
    let account = account(&server, Memory::holding(None));
    let pending = account.begin_sign_in().await.unwrap();
    let redirect = value(pending.url(), "redirect_uri").unwrap();
    let state = value(pending.url(), "state").unwrap();
    let browser = async {
        let forged = visit(&redirect, "code=forged&state=other").await;
        let elsewhere = visit(&redirect.replace("/auth/callback", "/else"), &format!("code=x&state={state}")).await;
        let real = visit(&redirect, &format!("code=real&state={state}")).await;
        (forged, elsewhere, real)
    };

    let (outcome, (forged, elsewhere, real)) = tokio::join!(account.finish_sign_in(pending, WAIT), browser);

    assert_eq!(outcome, Ok(()));
    assert!(forged.starts_with("HTTP/1.1 404"), "{forged}");
    assert!(elsewhere.starts_with("HTTP/1.1 404"), "{elsewhere}");
    assert!(real.starts_with("HTTP/1.1 200"), "{real}");
    assert_eq!(server.requests().len(), 1);
    assert_eq!(form(&server.requests()[0], "code").as_deref(), Some("real"));
}

#[tokio::test]
async fn a_refused_incomplete_or_unanswered_sign_in_exchanges_nothing() {
    let server = FixtureServer::start(Vec::new());
    let store = Arc::new(Memory::default());
    let account = account(&server, store.clone());

    let (_, denied) = sign_in(&account, "error=access_denied").await;
    let (_, unregistered) = sign_in(&account, "code=c").await;
    let pending = account.begin_sign_in().await.unwrap();
    let silent = account.finish_sign_in(pending, Duration::from_millis(50)).await;

    assert_eq!(denied, Err(SignInError::Denied));
    assert_eq!(unregistered, Err(SignInError::Incomplete));
    assert_eq!(silent, Err(SignInError::TimedOut));
    assert!(server.requests().is_empty());
    assert!(!account.signed_in().await);
}

#[tokio::test]
async fn a_failed_exchange_keeps_the_issued_client_for_the_next_try_but_no_token() {
    let no_plan = answer(200, r#"{"access_token":"a","refresh_token":"r","scope":"openid email"}"#);
    for (reply, expected) in [
        (no_plan, SignInError::PlanNotAllowed),
        (answer(400, r#"{"error":"invalid_grant"}"#), SignInError::Rejected("invalid_grant".to_string())),
    ] {
        let server = FixtureServer::start(vec![reply]);
        let store = Arc::new(Memory::default());

        let (_, outcome) = sign_in(&account(&server, store.clone()), "code=c&client_id=oaiapp_new").await;

        assert_eq!(outcome, Err(expected));
        assert_eq!(store.client_id().as_deref(), Some("oaiapp_new"));
        assert_eq!(store.refresh(), None);
    }
}

#[tokio::test]
async fn the_bearer_is_refreshed_once_and_the_rotated_refresh_token_is_saved() {
    let server = FixtureServer::start(vec![granted("access-2", "refresh-2")]);
    let store = Memory::holding(Some("refresh-1"));
    let account = account(&server, store.clone());

    let (first, second) = tokio::join!(account.bearer(), account.bearer());

    assert_eq!(first.unwrap().expose(), "access-2");
    assert_eq!(second.unwrap().expose(), "access-2");
    assert_eq!(server.requests().len(), 1);
    let refresh = &server.requests()[0];
    assert_eq!(form(refresh, "grant_type").as_deref(), Some("refresh_token"));
    assert_eq!(form(refresh, "client_id").as_deref(), Some("oaiapp_saved"));
    assert_eq!(form(refresh, "refresh_token").as_deref(), Some("refresh-1"));
    assert_eq!(form(refresh, "resource").as_deref(), Some("https://api.openai.com/v1"));
    assert_eq!(form(refresh, "scope"), None);
    assert_eq!(store.refresh().as_deref(), Some("refresh-2"));
}

#[tokio::test]
async fn an_unusable_refresh_token_is_dropped_and_a_passing_failure_keeps_it() {
    for code in [
        "invalid_grant",
        "invalid_refresh_token",
        "token_expired",
        "refresh_token_expired",
        "refresh_token_invalidated",
        "refresh_token_reused",
    ] {
        for body in [format!(r#"{{"error":"{code}"}}"#), format!(r#"{{"error":{{"code":"{code}"}}}}"#)] {
            let server = FixtureServer::start(vec![answer(400, &body)]);
            let store = Memory::holding(Some("refresh-1"));

            let error = account(&server, store.clone()).bearer().await.unwrap_err();

            assert_eq!(error.kind, ErrorKind::Auth, "{body}");
            assert_eq!(store.refresh(), None, "{body}");
            assert_eq!(store.client_id().as_deref(), Some("oaiapp_saved"));
        }
    }
    let server = FixtureServer::start(vec![answer(503, "down")]);
    let store = Memory::holding(Some("refresh-1"));

    let error = account(&server, store.clone()).bearer().await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Overloaded);
    assert_eq!(store.refresh().as_deref(), Some("refresh-1"));
}

#[tokio::test]
async fn signing_out_revokes_the_refresh_token_and_keeps_the_registration() {
    let server = FixtureServer::start(vec![granted("access-2", "refresh-2"), answer(200, "")]);
    let store = Memory::holding(Some("refresh-1"));
    let account = account(&server, store.clone());
    account.bearer().await.unwrap();

    account.sign_out().await.unwrap();

    let revoke = &server.requests()[1];
    assert_eq!(revoke.path, "/revoke");
    assert_eq!(form(revoke, "token").as_deref(), Some("refresh-2"));
    assert_eq!(form(revoke, "token_type_hint").as_deref(), Some("refresh_token"));
    assert_eq!(form(revoke, "client_id").as_deref(), Some("oaiapp_saved"));
    assert_eq!(store.refresh(), None);
    assert_eq!(store.client_id().as_deref(), Some("oaiapp_saved"));
    assert_eq!(account.bearer().await.unwrap_err().kind, ErrorKind::Auth);
}

#[tokio::test]
async fn a_sign_out_openai_does_not_confirm_still_forgets_the_token_here_and_says_so() {
    let server = FixtureServer::start(vec![answer(503, "down")]);
    let store = Memory::holding(Some("refresh-1"));

    let outcome = account(&server, store.clone()).sign_out().await;

    assert!(outcome.is_err());
    assert_eq!(store.refresh(), None);
}

#[tokio::test]
async fn tokens_never_show_in_debug_output_or_errors() {
    let server = FixtureServer::start(vec![answer(400, r#"{"error":"refresh-secret-value"}"#)]);
    let store = Memory::holding(Some("refresh-secret-value"));
    let account = account(&server, store.clone());
    let pending = account.begin_sign_in().await.unwrap();

    let saved = format!("{:?}", store.load().await);
    let shown = format!("{saved} {:?} {:?}", pending, account.bearer().await);

    assert!(!shown.contains("secret-value"), "{shown}");
    assert!(!shown.contains("code_challenge"), "{shown}");
}

#[test]
fn a_registration_survives_storage() {
    let registration = Registration {
        host_id: "urn:uuid:host".to_string(),
        client_id: Some("oaiapp_x".to_string()),
        refresh_token: Some(Secret::new("r".to_string())),
    };

    let back = Registration::parse(&registration.to_json()).unwrap();

    assert_eq!(back.host_id, registration.host_id);
    assert_eq!(back.client_id, registration.client_id);
    assert_eq!(back.refresh_token.unwrap().expose(), "r");
    assert!(Registration::parse("not json").is_none());
    assert!(Registration::parse("{}").is_none());
}

#[tokio::test]
async fn a_renewal_during_a_sign_in_is_not_overwritten_by_what_the_sign_in_started_with() {
    let server = FixtureServer::start(vec![granted("a2", "refresh-2"), answer(400, r#"{"error":"invalid_grant"}"#)]);
    let store = Memory::holding(Some("refresh-1"));
    let account = account(&server, store.clone());
    let pending = account.begin_sign_in().await.unwrap();
    account.bearer().await.unwrap();
    let redirect = value(pending.url(), "redirect_uri").unwrap();
    let query = format!("code=c&state={}", value(pending.url(), "state").unwrap());

    let (outcome, _) = tokio::join!(account.finish_sign_in(pending, WAIT), visit(&redirect, &query));

    assert_eq!(outcome, Err(SignInError::Rejected("invalid_grant".to_string())));
    assert_eq!(store.refresh().as_deref(), Some("refresh-2"));
}

#[tokio::test]
async fn an_unusable_token_is_revoked_unless_another_sign_in_is_kept() {
    let no_plan = || answer(200, r#"{"access_token":"a","refresh_token":"refresh-useless","scope":"openid"}"#);
    let unusable = FixtureServer::start(vec![no_plan(), answer(200, "")]);

    let (_, outcome) = sign_in(&account(&unusable, Memory::holding(None)), "code=c").await;

    assert_eq!(outcome, Err(SignInError::PlanNotAllowed));
    assert_eq!(unusable.requests()[1].path, "/revoke");
    assert_eq!(form(&unusable.requests()[1], "token").as_deref(), Some("refresh-useless"));

    let kept = FixtureServer::start(vec![no_plan()]);
    let (_, outcome) = sign_in(&account(&kept, Memory::holding(Some("refresh-1"))), "code=c").await;
    assert_eq!(outcome, Err(SignInError::PlanNotAllowed));
    assert_eq!(kept.requests().len(), 1);
}

#[derive(Default)]
struct RotatedElsewhere(Mutex<(usize, Vec<Option<String>>)>);

#[async_trait]
impl RegistrationStore for RotatedElsewhere {
    async fn load(&self) -> Option<Registration> {
        let mut seen = self.0.lock().unwrap();
        seen.0 += 1;
        let token = if seen.0 == 1 { "refresh-1" } else { "refresh-2" };
        Some(Registration {
            host_id: "urn:uuid:host".to_string(),
            client_id: Some("oaiapp_saved".to_string()),
            refresh_token: Some(Secret::new(token.to_string())),
        })
    }

    async fn save(&self, registration: &Registration) {
        let token = registration.refresh_token.as_ref().map(|token| token.expose().to_string());
        self.0.lock().unwrap().1.push(token);
    }
}

#[tokio::test]
async fn a_token_already_renewed_by_another_copy_of_the_app_is_not_forgotten() {
    let server = FixtureServer::start(vec![answer(400, r#"{"error":"refresh_token_reused"}"#)]);
    let store = Arc::new(RotatedElsewhere::default());
    let base = server.base_url();
    let endpoints = ChatGptEndpoints { token: format!("{base}/token"), ..ChatGptEndpoints::default() };
    let account = ChatGptAccount::new(endpoints, store.clone()).unwrap();

    let error = account.bearer().await.unwrap_err();

    assert_eq!(error.kind, ErrorKind::Overloaded);
    assert!(store.0.lock().unwrap().1.is_empty());
}

#[tokio::test]
async fn another_registration_is_accepted_only_once_signed_out() {
    let server = FixtureServer::start(vec![granted("a", "r")]);
    let signed_out = Memory::holding(None);
    let (_, outcome) = sign_in(&account(&server, signed_out.clone()), "code=c&client_id=oaiapp_other").await;
    assert_eq!(outcome, Ok(()));
    assert_eq!(signed_out.client_id().as_deref(), Some("oaiapp_other"));
    assert_eq!(form(&server.requests()[0], "client_id").as_deref(), Some("oaiapp_other"));

    let server = FixtureServer::start(Vec::new());
    let signed_in = Memory::holding(Some("refresh-1"));
    let (_, outcome) = sign_in(&account(&server, signed_in.clone()), "code=c&client_id=oaiapp_other").await;
    assert_eq!(outcome, Err(SignInError::Incomplete));
    assert_eq!(signed_in.client_id().as_deref(), Some("oaiapp_saved"));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn an_unanswered_or_refused_registration_is_forgotten_only_while_signed_out() {
    let server = FixtureServer::start(vec![answer(401, r#"{"error":"invalid_client"}"#)]);
    for (refresh, kept) in [(None, None), (Some("refresh-1"), Some("oaiapp_saved"))] {
        let store = Memory::holding(refresh);
        let account = account(&server, store.clone());
        let pending = account.begin_sign_in().await.unwrap();

        let outcome = account.finish_sign_in(pending, Duration::from_millis(50)).await;

        assert_eq!(outcome, Err(SignInError::TimedOut));
        assert_eq!(store.client_id().as_deref(), kept);
    }
    let store = Memory::holding(None);

    let (_, outcome) = sign_in(&account(&server, store.clone()), "code=c").await;

    assert_eq!(outcome, Err(SignInError::Rejected("invalid_client".to_string())));
    assert_eq!(store.client_id(), None);
}

#[tokio::test]
async fn an_idle_connection_does_not_hold_up_the_browser() {
    let server = FixtureServer::start(vec![granted("a", "r")]);
    let account = account(&server, Memory::holding(None));
    let pending = account.begin_sign_in().await.unwrap();
    let redirect = value(pending.url(), "redirect_uri").unwrap();
    let query = format!("code=c&state={}", value(pending.url(), "state").unwrap());
    let port = Url::parse(&redirect).unwrap().port().unwrap();
    let _idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();

    let finishing = account.finish_sign_in(pending, Duration::from_secs(3));
    let (outcome, _) = tokio::join!(finishing, visit(&redirect, &query));

    assert_eq!(outcome, Ok(()));
}

#[tokio::test]
async fn a_nearly_expired_or_rejected_access_token_is_renewed_and_the_old_refresh_token_stays_without_a_new_one() {
    let short = r#"{"access_token":"short","expires_in":30}"#;
    let long = r#"{"access_token":"long","expires_in":3600}"#;
    let server = FixtureServer::start(vec![answer(200, short), answer(200, long), answer(200, long)]);
    let store = Memory::holding(Some("refresh-1"));
    let account = account(&server, store.clone());

    assert_eq!(account.bearer().await.unwrap().expose(), "short");
    assert_eq!(account.bearer().await.unwrap().expose(), "long");
    assert_eq!(account.bearer().await.unwrap().expose(), "long");
    assert_eq!(server.requests().len(), 2);
    account.rejected().await;
    account.bearer().await.unwrap();

    assert_eq!(server.requests().len(), 3);
    assert_eq!(store.refresh().as_deref(), Some("refresh-1"));
}

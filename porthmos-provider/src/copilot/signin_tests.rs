use std::time::Duration;

use super::*;
use crate::testing::server::{Canned, FixtureServer};

fn reply(json: &str) -> Canned {
    Canned { status: 200, chunks: vec![(json.as_bytes().to_vec(), Duration::ZERO)], ..Canned::default() }
}

fn code_reply(address: &str, lifetime: u64) -> Canned {
    reply(&format!(
        r#"{{"device_code":"secret-device","user_code":"ABCD-1234","verification_uri":"{address}","expires_in":{lifetime},"interval":0}}"#
    ))
}

fn endpoints(server: &FixtureServer) -> CopilotEndpoints {
    CopilotEndpoints {
        device_code: format!("{}/device/code", server.base_url()),
        token: format!("{}/token", server.base_url()),
    }
}

async fn finish_after(replies: Vec<Canned>) -> Result<Secret, SignInError> {
    let mut all = vec![code_reply("https://github.com/login/device", 900)];
    all.extend(replies);
    let server = FixtureServer::start(all);
    let endpoints = endpoints(&server);
    let code = begin_device_sign_in(&endpoints, "client", "read:user").await?;
    finish_device_sign_in(&endpoints, "client", &code).await
}

#[tokio::test]
async fn pending_then_granted_returns_the_token() {
    let pending = reply(r#"{"error":"authorization_pending"}"#);
    let token = finish_after(vec![pending, reply(r#"{"access_token":"gho_abc","token_type":"bearer"}"#)]).await;
    assert_eq!(token.unwrap().expose(), "gho_abc");
}

#[tokio::test]
async fn the_requests_carry_the_client_id_and_never_a_secret() {
    let server = FixtureServer::start(vec![
        code_reply("https://github.com/login/device", 900),
        reply(r#"{"access_token":"gho_abc"}"#),
    ]);
    let endpoints = endpoints(&server);
    let code = begin_device_sign_in(&endpoints, "client", "read:user").await.unwrap();
    assert_eq!(code.user_code, "ABCD-1234");
    finish_device_sign_in(&endpoints, "client", &code).await.unwrap();
    let sent: Vec<String> =
        server.requests().iter().map(|request| String::from_utf8_lossy(&request.body).into_owned()).collect();
    assert_eq!(sent[0], "client_id=client&scope=read%3Auser");
    assert!(sent[1].contains("device_code=secret-device") && !sent[1].contains("client_secret"));
}

#[test]
fn slow_down_adds_five_seconds_to_the_interval() {
    assert_eq!(wait_after("slow_down", Duration::from_secs(5)), Ok(Duration::from_secs(10)));
    assert_eq!(wait_after("authorization_pending", Duration::from_secs(5)), Ok(Duration::from_secs(5)));
}

#[tokio::test]
async fn refusals_are_told_apart() {
    let after = |json: &str| finish_after(vec![reply(json)]);
    assert_eq!(after(r#"{"error":"access_denied"}"#).await.unwrap_err(), SignInError::Denied);
    assert_eq!(after(r#"{"error":"expired_token"}"#).await.unwrap_err(), SignInError::TimedOut);
    assert_eq!(
        after(r#"{"error":"device_flow_disabled"}"#).await.unwrap_err(),
        SignInError::Rejected("device_flow_disabled".into())
    );
}

#[tokio::test]
async fn a_code_that_has_run_out_times_out() {
    let server = FixtureServer::start(vec![code_reply("https://github.com/login/device", 0)]);
    let endpoints = endpoints(&server);
    let code = begin_device_sign_in(&endpoints, "client", "read:user").await.unwrap();
    assert_eq!(finish_device_sign_in(&endpoints, "client", &code).await.unwrap_err(), SignInError::TimedOut);
}

#[tokio::test]
async fn a_verification_address_off_github_is_refused() {
    for address in
        ["https://github.com.evil.example/device", "http://github.com/login/device", "https://evil@evil.example/"]
    {
        let server = FixtureServer::start(vec![code_reply(address, 900)]);
        let outcome = begin_device_sign_in(&endpoints(&server), "client", "read:user").await;
        assert_eq!(outcome.unwrap_err(), SignInError::Incomplete, "{address}");
    }
}

#[tokio::test]
async fn debug_shows_no_code() {
    let server = FixtureServer::start(vec![code_reply("https://github.com/login/device", 900)]);
    let code = begin_device_sign_in(&endpoints(&server), "client", "read:user").await.unwrap();
    let shown = format!("{code:?}");
    assert!(!shown.contains("secret-device") && !shown.contains("ABCD"), "{shown}");
}

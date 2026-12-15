use std::{sync::Arc, time::Duration};

use porthmos_provider::{CopilotEndpoints, ProviderKind};
use porthmos_update::Pinned;

use crate::{
    Message,
    engine::{
        Command, Event,
        testing::{TestEngine, test_engine_with_secrets},
    },
    i18n,
    secrets::TestBackend,
};

const ACCOUNT: &str = "provider:copilot";

const PIN: Pinned<'static> =
    Pinned { version: "1.0", url: "http://127.0.0.1:1/never", sha256: "", bytes: 150, members: &["a/copilot-runtime"] };

/// Answers the device-code request, then every token request with `token_reply`.
async fn github(token_reply: &'static str) -> CopilotEndpoints {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0; 4096];
            let read = stream.read(&mut request).await.unwrap_or(0);
            let body = if String::from_utf8_lossy(&request[..read]).starts_with("POST /code") {
                r#"{"device_code":"secret-device","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":0}"#
            } else {
                token_reply
            };
            let reply = format!("HTTP/1.1 200 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(reply.as_bytes()).await;
        }
    });
    CopilotEndpoints { device_code: format!("{base}/code"), token: format!("{base}/token") }
}

fn put_runtime(t: &TestEngine) {
    let version = t.engine.agent_run.copilot.runtime_folder().join("1.0");
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(version.join("copilot-runtime"), b"x").unwrap();
}

async fn setup(token_reply: &'static str) -> (TestEngine, Arc<TestBackend>) {
    let backend = Arc::new(TestBackend::new());
    let mut t = test_engine_with_secrets(backend.clone());
    t.engine.use_copilot(github(token_reply).await, "client", PIN);
    (t, backend)
}

async fn until(t: &mut TestEngine, found: impl Fn(&Event) -> bool) -> Vec<Event> {
    let mut seen = t.drain();
    for _ in 0..500 {
        if seen.iter().any(&found) {
            return seen;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        seen.extend(t.drain());
    }
    panic!("not seen in {seen:?}");
}

fn ended(event: &Event) -> bool {
    matches!(event, Event::CopilotSignInEnded { .. })
}

fn sign_in(confirmed: bool) -> Command {
    Command::CopilotSignIn { download_confirmed: confirmed }
}

#[tokio::test]
async fn a_missing_runtime_is_announced_and_nothing_is_fetched() {
    let (mut t, _) = setup("{}").await;
    t.engine.handle_command(sign_in(false));
    let events = until(&mut t, |event| matches!(event, Event::CopilotNeedsDownload { bytes: 150 })).await;
    assert!(!events.iter().any(ended), "{events:?}");
}

#[tokio::test]
async fn sign_in_shows_the_code_then_saves_the_token() {
    let (mut t, backend) = setup(r#"{"access_token":"gho-secret-value"}"#).await;
    put_runtime(&t);
    t.engine.handle_command(sign_in(false));
    let events = until(&mut t, |event| matches!(event, Event::ProviderKeySaved { .. })).await;
    let code = events.iter().find_map(|event| match event {
        Event::CopilotSignInStarted { code, url } => Some((code.expose().to_string(), url.expose().to_string())),
        _ => None,
    });
    assert_eq!(code, Some(("ABCD-1234".into(), "https://github.com/login/device".into())));
    assert!(events.iter().any(|event| matches!(event, Event::CopilotSignInEnded { error: None })), "{events:?}");
    assert_eq!(backend.stored(ACCOUNT).as_deref(), Some("gho-secret-value"));
    t.assert_secret_nowhere("gho-secret-value", &events);
    t.assert_secret_nowhere("secret-device", &events);
}

#[tokio::test]
async fn a_refused_sign_in_says_why() {
    let (mut t, backend) = setup(r#"{"error":"access_denied"}"#).await;
    put_runtime(&t);
    t.engine.handle_command(sign_in(false));
    let events = until(&mut t, ended).await;
    let expected = Some(Message::new(i18n::text("copilot.denied")));
    assert!(
        events.iter().any(|e| matches!(e, Event::CopilotSignInEnded { error } if *error == expected)),
        "{events:?}"
    );
    assert_eq!(backend.stored(ACCOUNT), None);
}

#[tokio::test]
async fn cancel_stops_the_wait() {
    let (mut t, backend) = setup(r#"{"error":"authorization_pending"}"#).await;
    put_runtime(&t);
    t.engine.handle_command(sign_in(false));
    until(&mut t, |event| matches!(event, Event::CopilotSignInStarted { .. })).await;
    t.engine.handle_command(Command::CopilotCancel);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!t.drain().iter().any(ended));
    assert_eq!(backend.stored(ACCOUNT), None);
}

#[tokio::test]
async fn without_a_client_id_sign_in_says_so() {
    let (mut t, _) = setup("{}").await;
    t.engine.use_copilot(github("{}").await, "", PIN);
    t.engine.handle_command(sign_in(true));
    let events = until(&mut t, ended).await;
    let expected = Some(Message::new(i18n::text("copilot.no_client_id")));
    assert!(
        events.iter().any(|e| matches!(e, Event::CopilotSignInEnded { error } if *error == expected)),
        "{events:?}"
    );
}

#[tokio::test]
async fn sign_out_forgets_the_token_and_removes_the_runtime_only_when_asked() {
    let (mut t, backend) = setup("{}").await;
    for remove_runtime in [false, true] {
        backend.put(ACCOUNT, "gho-old");
        put_runtime(&t);
        t.engine.handle_command(Command::CopilotSignOut { remove_runtime });
        until(&mut t, |event| {
            matches!(event, Event::ProviderKeySaved { provider, .. } if provider.kind() == ProviderKind::Copilot)
        })
        .await;
        assert_eq!(backend.stored(ACCOUNT), None);
        assert_eq!(t.engine.agent_run.copilot.runtime_folder().exists(), !remove_runtime);
    }
}

/// An Auth error forgets the token, so a program that is only missing must not report one.
#[tokio::test]
async fn a_missing_runtime_is_not_reported_as_a_rejected_token() {
    let (t, _) = setup("{}").await;
    let hub = &t.engine.agent_run.copilot.hub;
    let error = hub.provider(porthmos_provider::Secret::new("gho".to_string())).err().unwrap();
    assert_ne!(error.kind, porthmos_provider::ErrorKind::Auth);
}

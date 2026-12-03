use porthmos_vfs::{ErrorKind, ProtocolError};

use super::*;

#[test]
fn user_message_formats_context_and_error_on_separate_lines() {
    let err = anyhow::anyhow!("connection timed out");
    assert_eq!(
        user_message("Unable to connect to production", &err),
        "Unable to connect to production:\nconnection timed out"
    );
}

fn failure(kind: ErrorKind) -> ProtocolError {
    ProtocolError::new(kind, anyhow::anyhow!("detail"))
}

#[test]
fn connect_failures_keep_their_established_wording() {
    assert_eq!(
        connect_failure_message(&failure(ErrorKind::Connect), "web", "SFTP"),
        "Unable to connect to web:\ndetail"
    );
    assert_eq!(
        connect_failure_message(&failure(ErrorKind::Auth), "web", "SFTP"),
        "Authentication error for web:\ndetail"
    );
    assert_eq!(
        connect_failure_message(&failure(ErrorKind::AuthRejected), "web", "SFTP"),
        "Authentication failed for web"
    );
    assert_eq!(
        connect_failure_message(&failure(ErrorKind::SessionStart), "web", "SFTP"),
        "Connected to web but failed to start SFTP:\ndetail"
    );
    assert_eq!(connect_failure_message(&failure(ErrorKind::Cancelled), "web", "SFTP"), "Connection cancelled");
    assert_eq!(connect_failure_message(&failure(ErrorKind::Other), "web", "SFTP"), "Unable to connect to web:\ndetail");
}

#[test]
fn notices_stay_longer_the_more_serious_they_are() {
    use std::time::Duration;

    assert_eq!(Severity::Info.lifetime(), Duration::from_secs(4));
    assert_eq!(Severity::Warning.lifetime(), Duration::from_secs(8));
    assert_eq!(Severity::Error.lifetime(), Duration::from_secs(15));
}

fn through_a_library(error: std::io::Error) -> ProtocolError {
    ProtocolError::new(ErrorKind::Connect, anyhow::Error::from(error).context("transport"))
}

#[test]
fn common_network_failures_are_said_in_plain_words() {
    use std::io;
    for (error, key) in [
        (io::Error::from(io::ErrorKind::ConnectionRefused), "connection.refused"),
        (io::Error::from(io::ErrorKind::TimedOut), "connection.timed_out"),
        (io::Error::from(io::ErrorKind::HostUnreachable), "connection.unreachable"),
        (io::Error::from(io::ErrorKind::NetworkUnreachable), "connection.unreachable"),
        (
            io::Error::other("failed to lookup address information: Name or service not known"),
            "connection.unknown_host",
        ),
    ] {
        let message = connect_failure_message(&through_a_library(error), "web", "SFTP");

        assert_eq!(message.summary(), "Unable to connect to web");
        assert_eq!(message.cause(), Some(crate::i18n::text(key).as_str()), "{key}");
    }
}

#[tokio::test]
async fn every_protocol_says_a_closed_port_in_plain_words() {
    struct Silent;
    #[porthmos_vfs::async_trait]
    impl porthmos_vfs::Prompter for Silent {
        async fn ask(&mut self, _: porthmos_vfs::Question) -> Option<porthmos_vfs::Answer> {
            None
        }
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let folder = tempfile::tempdir().unwrap();
    let paths = crate::paths::Paths::in_dir(folder.path());
    let mut raw = Vec::new();
    for protocol in crate::builtin_protocols(&paths) {
        let target = porthmos_vfs::Target {
            name: "web".to_string(),
            host: "127.0.0.1".to_string(),
            port,
            username: "me".to_string(),
            password: Some("secret".to_string()),
            options: [("secret_access_key", "secret"), ("tls", "none")]
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .into(),
        };
        let Err(error) = protocol.connect(&target, &mut Silent).await else {
            panic!("{} connected to a closed port", protocol.id());
        };
        let message = connect_failure_message(&error, "web", protocol.display_name());
        if message.cause() != Some(crate::i18n::text("connection.refused").as_str()) {
            raw.push(format!("{}: {message}", protocol.id()));
        }
    }
    assert!(raw.is_empty(), "{raw:#?}");
}

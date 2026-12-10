use std::sync::Mutex;

use porthmos_redact::PathRules;
use porthmos_vfs::testing::FakeRunner;
use serde_json::json;

use super::*;
use crate::desk::Desk;
use crate::tools::testing::answering_bytes;

#[derive(Default)]
struct Recording(Mutex<Vec<DeskRequest>>);

#[async_trait]
impl Desk for Recording {
    async fn perform(&self, request: DeskRequest) -> Result<String, String> {
        self.0.lock().unwrap().push(request);
        Ok("done".to_string())
    }
}

async fn call(
    tool: &dyn Tool, runner: &FakeRunner, desk: &Recording, arguments: Value,
) -> Result<ToolOutput, ToolError> {
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner, rules: &rules, desk: Some(desk) };
    tool.call(&context, &arguments).await
}

#[tokio::test]
async fn secret_files_are_neither_uploaded_nor_downloaded() {
    let (runner, desk) = (FakeRunner::new(), Recording::default());
    let secret = std::env::temp_dir().join(".ssh").join("id_ed25519");
    let upload = json!({"direction": "upload", "file": secret.to_str().unwrap(), "folder": "/tmp"});
    let download = json!({"direction": "download", "file": "/srv/app/.env"});

    for arguments in [upload, download] {
        assert_eq!(call(&TransferFile, &runner, &desk, arguments).await.unwrap_err(), ToolError::Withheld);
    }
    assert!(desk.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_download_goes_ahead_only_for_the_path_that_was_shown() {
    let desk = Recording::default();
    let arguments = json!({"direction": "download", "file": "/var/log/app.log"});

    let linked = answering_bytes(Some(0), b"/root/other\n", b"");
    assert!(call(&TransferFile, &linked, &desk, arguments.clone()).await.is_err());
    assert!(desk.0.lock().unwrap().is_empty());

    let real = answering_bytes(Some(0), b"/var/log/app.log\n", b"");
    call(&TransferFile, &real, &desk, arguments).await.unwrap();
    assert_eq!(*desk.0.lock().unwrap(), [DeskRequest::Download { file: "/var/log/app.log".to_string() }]);
}

#[test]
fn a_transfer_needs_absolute_paths_and_always_asks() {
    for arguments in [
        json!({"direction": "upload", "file": "notes.txt", "folder": "/tmp"}),
        json!({"direction": "upload", "file": "/home/a/notes.txt"}),
        json!({"direction": "download", "file": "relative"}),
        json!({"direction": "download", "file": "/a", "folder": "/b"}),
        json!({"direction": "sideways", "file": "/a"}),
    ] {
        assert!(TransferFile.preview(&arguments).is_err(), "{arguments}");
    }
    assert_eq!(TransferFile.caution(&json!({})), Some(Caution::Sends));
    assert_eq!(CreateTunnel.caution(&json!({})), Some(Caution::Opens));
}

#[test]
fn the_card_says_which_side_a_tunnel_opens_on() {
    let remote = json!({"name": "web", "kind": "remote", "listen_port": 9000, "host": "localhost", "port": 3000});
    assert_eq!(
        CreateTunnel.preview(&remote).unwrap(),
        "save and start the tunnel \"web\": port 9000 on the server forwards to host localhost port 3000 as this computer reaches it"
    );
    assert!(CreateTunnel.preview(&json!({"name": "s", "kind": "socks", "listen_port": 1080})).is_ok());
    for arguments in [
        json!({"name": "s", "kind": "socks", "listen_port": 1080, "host": "db", "port": 1}),
        json!({"name": "l", "kind": "local", "listen_port": 1080}),
        json!({"name": "l", "kind": "local", "listen_port": 0, "host": "db", "port": 1}),
        json!({"name": "l", "kind": "local", "listen_port": 1, "host": "a b", "port": 1}),
    ] {
        assert!(CreateTunnel.preview(&arguments).is_err(), "{arguments}");
    }
}

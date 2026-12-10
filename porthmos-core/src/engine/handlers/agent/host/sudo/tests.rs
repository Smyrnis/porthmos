use std::sync::{Arc, Mutex};

use porthmos_vfs::{CommandOutput, CommandRunner, ProtocolError, async_trait};

use super::{Password, SudoRunner, with_password};
use crate::Passphrase;

#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<String>>,
    reply: &'static str,
}

#[async_trait]
impl CommandRunner for Recorder {
    async fn run_with_input(&self, _command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        self.seen.lock().unwrap().push(String::from_utf8_lossy(input).into_owned());
        Ok(CommandOutput { stdout: self.reply.as_bytes().to_vec(), stderr: Vec::new(), status: Some(0) })
    }
}

fn password(text: &str) -> Password {
    Arc::new(Mutex::new(Some(Passphrase::new(text.to_string()))))
}

#[test]
fn the_script_gets_a_sudo_that_answers_its_own_prompt_with_the_password_quoted() {
    let script = String::from_utf8(with_password(b"sudo -n systemctl restart nginx\n", "it's a pw")).unwrap();

    assert!(script.starts_with("sudo() { if [ \"$1\" = -n ]; then shift; fi; printf '%s\\n' "), "{script}");
    assert!(script.contains("command sudo -S -p ''"), "{script}");
    assert!(script.contains(r"'it'\''s a pw'"), "{script}");
    assert!(script.ends_with("sudo -n systemctl restart nginx\n"));
}

#[tokio::test]
async fn the_password_is_used_once_for_a_script_that_uses_sudo_and_is_taken_out_of_the_output() {
    let inner = Arc::new(Recorder { reply: "ok hunter2 ok", ..Recorder::default() });
    let runner = SudoRunner::new(inner.clone(), password("hunter2"));

    let first = runner.run_with_input("sh -s", b"sudo id").await.unwrap();
    let second = runner.run_with_input("sh -s", b"sudo id").await.unwrap();

    assert_eq!(String::from_utf8(first.stdout).unwrap(), "ok [REDACTED] ok");
    let seen = inner.seen.lock().unwrap();
    assert!(seen[0].contains("hunter2") && !seen[1].contains("hunter2"), "{seen:?}");
    assert_eq!(second.status, Some(0));
}

#[tokio::test]
async fn a_script_without_sudo_leaves_the_password_for_the_command_that_needs_it() {
    let inner = Arc::new(Recorder::default());
    let held = password("hunter2");
    let runner = SudoRunner::new(inner.clone(), held.clone());

    runner.run_with_input("sh -s", b"readlink -f /etc").await.unwrap();

    assert!(held.lock().unwrap().is_some());
    assert_eq!(inner.seen.lock().unwrap()[0], "readlink -f /etc");
}

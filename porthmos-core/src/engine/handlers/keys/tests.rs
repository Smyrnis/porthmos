use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use porthmos_keys::{KeyKind, generate};
use porthmos_vfs::{
    CommandOutput, CommandRunner, ProtocolError, async_trait,
    testing::{FakeFs, FakeRunner},
};
use tokio::time::timeout;

use super::{READ_COMMAND, write_command};
use crate::{
    Message, Severity,
    engine::{
        Command, Event, Passphrase,
        testing::{TestEngine, test_engine},
    },
};

#[derive(Default)]
struct Remote {
    file: Mutex<Option<String>>,
    writes: Mutex<usize>,
    reads: Mutex<usize>,
    fail_writes: Mutex<bool>,
}

fn out(stdout: &str) -> Result<CommandOutput, ProtocolError> {
    Ok(CommandOutput { stdout: stdout.as_bytes().to_vec(), stderr: Vec::new(), status: Some(0) })
}

fn failing(stderr: &str) -> Result<CommandOutput, ProtocolError> {
    Ok(CommandOutput { stdout: Vec::new(), stderr: stderr.as_bytes().to_vec(), status: Some(1) })
}

fn decoded(command: &str) -> String {
    let encoded = command.split("printf %s '").nth(1).unwrap().split('\'').next().unwrap();
    String::from_utf8(BASE64_STANDARD.decode(encoded).unwrap()).unwrap()
}

fn remote(initial: Option<&str>) -> (Arc<Remote>, Arc<FakeRunner>) {
    let state = Arc::new(Remote { file: Mutex::new(initial.map(str::to_string)), ..Remote::default() });
    let runner = FakeRunner::new();
    let seen = state.clone();
    runner.respond_with(move |command| {
        if command == READ_COMMAND {
            *seen.reads.lock().unwrap() += 1;
            return out(seen.file.lock().unwrap().as_deref().unwrap_or(""));
        }
        if command.starts_with("umask 077;") {
            if *seen.fail_writes.lock().unwrap() {
                return failing("Permission denied");
            }
            *seen.writes.lock().unwrap() += 1;
            *seen.file.lock().unwrap() = Some(decoded(command));
            return out("");
        }
        failing("unexpected command")
    });
    (state, runner)
}

fn connected(t: &mut TestEngine, name: &str, runner: Arc<dyn CommandRunner>) {
    t.add_session_with(name, Arc::new(FakeFs::new().with_runner(runner)));
}

fn with_home(t: &mut TestEngine) -> std::path::PathBuf {
    let home = t.dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    t.engine.host.env.home = Some(home.clone());
    home
}

async fn pump(t: &mut TestEngine, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let mut events = t.drain();
    timeout(Duration::from_secs(60), async {
        while !done(&events) {
            tokio::select! {
                event = t.events.recv() => events.push(event.unwrap()),
                internal = t.internal.recv() => t.engine.handle_internal(internal.unwrap()),
            }
        }
    })
    .await
    .expect("the condition is met");
    events
}

fn has(events: &[Event], test: impl Fn(&Event) -> bool) -> bool {
    events.iter().any(test)
}

fn public(comment: &str) -> String {
    generate(KeyKind::Ed25519, comment, None).unwrap().public_line
}

fn authorized_event(events: &[Event]) -> Option<&Result<Vec<porthmos_keys::authorized::Entry>, Message>> {
    events.iter().find_map(|event| match event {
        Event::AuthorizedKeys { outcome, .. } => Some(outcome),
        _ => None,
    })
}

#[tokio::test]
async fn listing_keys_reads_the_ssh_folder_of_the_home_folder() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    let made = generate(KeyKind::Ed25519, "me", None).unwrap();
    porthmos_keys::local::save(&home.join(".ssh"), "id_work", &made).unwrap();

    t.engine.handle_command(Command::ListKeys);
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    let Some(Event::Keys(keys)) = events.iter().find(|event| matches!(event, Event::Keys(_))) else {
        panic!("{events:?}");
    };
    assert_eq!(keys.len(), 1);
    assert_eq!((keys[0].name.as_str(), keys[0].info.fingerprint.as_str()), ("id_work", made.fingerprint.as_str()));
}

#[tokio::test]
async fn listing_keys_without_a_home_folder_gives_an_empty_list() {
    let mut t = test_engine();

    t.engine.handle_command(Command::ListKeys);
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    assert!(events.iter().any(|event| matches!(event, Event::Keys(keys) if keys.is_empty())));
}

#[tokio::test]
async fn generating_saves_the_pair_private_and_announces_it_with_a_fresh_list() {
    let mut t = test_engine();
    let home = with_home(&mut t);

    t.engine.handle_command(Command::GenerateKey {
        kind: KeyKind::Ed25519,
        name: "work".into(),
        comment: "me@pc".into(),
        passphrase: Passphrase::new(String::new()),
    });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    let Some(Event::KeyGenerated { name, fingerprint }) =
        events.iter().find(|event| matches!(event, Event::KeyGenerated { .. }))
    else {
        panic!("{events:?}");
    };
    assert_eq!(name, "work");
    assert!(fingerprint.starts_with("SHA256:"));
    assert!(home.join(".ssh/work").exists() && home.join(".ssh/work.pub").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(home.join(".ssh/work")).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[tokio::test]
async fn a_passphrase_makes_an_encrypted_key_and_never_shows_in_debug_output() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    let command = Command::GenerateKey {
        kind: KeyKind::Ed25519,
        name: "locked".into(),
        comment: String::new(),
        passphrase: Passphrase::new("hunter2-very-secret".into()),
    };
    assert!(!format!("{command:?}").contains("hunter2"), "{command:?}");

    t.engine.handle_command(command);
    pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    let keys = porthmos_keys::local::scan(&home.join(".ssh"));
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].private, porthmos_keys::local::PrivateState::Encrypted);
    let stored = std::fs::read_to_string(home.join(".ssh/locked")).unwrap();
    assert!(!stored.contains("hunter2"));
}

#[tokio::test]
async fn a_bad_name_a_bad_comment_or_an_existing_file_fail_without_writing_over_anything() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/taken"), "mine").unwrap();
    let ask = |t: &mut TestEngine, name: &str, comment: &str| {
        t.engine.handle_command(Command::GenerateKey {
            kind: KeyKind::Ed25519,
            name: name.into(),
            comment: comment.into(),
            passphrase: Passphrase::default(),
        });
    };

    ask(&mut t, "../evil", "");
    ask(&mut t, "fine", "two\nlines");
    ask(&mut t, "taken", "");
    let events =
        pump(&mut t, |events| events.iter().filter(|event| matches!(event, Event::KeyFailed(_))).count() == 3).await;

    let failures: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::KeyFailed(message) => Some(message.to_string()),
            _ => None,
        })
        .collect();
    assert!(failures[2].contains("taken"), "{failures:?}");
    assert_eq!(std::fs::read_to_string(home.join(".ssh/taken")).unwrap(), "mine");
    assert!(!home.join("evil").exists() && !home.join(".ssh/fine").exists());
    assert!(!events.iter().any(|event| matches!(event, Event::KeyGenerated { .. })));
}

#[tokio::test]
async fn generating_without_a_home_folder_says_so() {
    let mut t = test_engine();

    t.engine.handle_command(Command::GenerateKey {
        kind: KeyKind::Ed25519,
        name: "k".into(),
        comment: String::new(),
        passphrase: Passphrase::default(),
    });

    assert!(t.drain().iter().any(|event| matches!(event, Event::KeyFailed(_))));
}

#[tokio::test]
async fn installing_adds_the_key_keeps_every_other_line_and_writes_one_encoded_command() {
    let mut t = test_engine();
    let (state, runner) = remote(Some("# mine\nssh-ed25519 AAAAexistingline old"));
    connected(&mut t, "alpha", runner.clone());
    let new = public("new");

    t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: new.clone() });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

    let stored = state.file.lock().unwrap().clone().unwrap();
    assert_eq!(stored, format!("# mine\nssh-ed25519 AAAAexistingline old\n{new}\n"));
    assert!(events.iter().any(|event| matches!(event, Event::KeyInstalled { added: true, .. })));
    assert_eq!(authorized_event(&events).unwrap().as_ref().unwrap().len(), 1);
    assert!(runner.commands().iter().all(|command| !command.contains(&new)), "the key text is only sent encoded");
}

#[tokio::test]
async fn installing_into_a_missing_file_creates_it() {
    let mut t = test_engine();
    let (state, runner) = remote(None);
    connected(&mut t, "alpha", runner);
    let new = public("new");

    t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: new.clone() });
    pump(&mut t, |events| has(events, |event| matches!(event, Event::KeyInstalled { .. }))).await;

    assert_eq!(state.file.lock().unwrap().clone().unwrap(), format!("{new}\n"));
}

#[tokio::test]
async fn installing_a_key_that_is_already_there_writes_nothing() {
    let mut t = test_engine();
    let new = public("new");
    let (state, runner) = remote(Some(&format!("{new}\n")));
    connected(&mut t, "alpha", runner);

    t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: new });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::KeyInstalled { .. }))).await;

    assert!(events.iter().any(|event| matches!(event, Event::KeyInstalled { added: false, .. })));
    assert_eq!(*state.writes.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_pasted_value_that_is_not_one_public_key_never_reaches_the_server() {
    let mut t = test_engine();
    let (state, runner) = remote(Some(""));
    connected(&mut t, "alpha", runner.clone());
    let good = public("good");

    for bad in ["hello", "", &format!("{good}\n{}", public("second")), &format!("{good}\0")] {
        t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: bad.to_string() });
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(runner.commands().is_empty());
    assert_eq!(*state.writes.lock().unwrap(), 0);
    assert_eq!(t.drain().iter().filter(|event| matches!(event, Event::Notice { .. })).count(), 4);
}

#[tokio::test]
async fn a_comment_full_of_shell_characters_is_stored_as_data_and_never_runs() {
    let mut t = test_engine();
    let (state, runner) = remote(Some(""));
    connected(&mut t, "alpha", runner.clone());
    let hostile = public("'; rm -rf / # $(reboot) `x`");

    t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: hostile.clone() });
    pump(&mut t, |events| has(events, |event| matches!(event, Event::KeyInstalled { .. }))).await;

    assert_eq!(state.file.lock().unwrap().clone().unwrap(), format!("{hostile}\n"));
    for command in runner.commands() {
        assert!(!command.contains("rm -rf") && !command.contains("reboot"), "{command}");
    }
}

#[tokio::test]
async fn installing_on_a_connection_that_cannot_run_commands_or_is_not_connected_does_nothing() {
    let mut t = test_engine();
    t.add_session_with("plain", Arc::new(FakeFs::new()));

    t.engine.handle_command(Command::InstallKey { connection: "plain".into(), public_line: public("k") });
    t.engine.handle_command(Command::InstallKey { connection: "ghost".into(), public_line: public("k") });

    let notices: Vec<_> = t.drain().into_iter().filter(|event| matches!(event, Event::Notice { .. })).collect();
    assert_eq!(notices.len(), 2, "{notices:?}");
}

#[tokio::test]
async fn a_refused_write_is_reported_as_an_error_and_nothing_is_announced_as_installed() {
    let mut t = test_engine();
    let (state, runner) = remote(Some(""));
    *state.fail_writes.lock().unwrap() = true;
    connected(&mut t, "alpha", runner);

    t.engine.handle_command(Command::InstallKey { connection: "alpha".into(), public_line: public("k") });
    let events =
        pump(&mut t, |events| has(events, |event| matches!(event, Event::Notice { severity: Severity::Error, .. })))
            .await;

    assert!(!events.iter().any(|event| matches!(event, Event::KeyInstalled { .. })));
    let shown = events
        .iter()
        .find_map(|event| match event {
            Event::Notice { message, .. } => Some(message.to_string()),
            _ => None,
        })
        .unwrap();
    assert!(shown.contains("Permission denied"), "{shown}");
}

#[tokio::test]
async fn listing_the_servers_keys_returns_each_with_its_fingerprint() {
    let mut t = test_engine();
    let one = generate(KeyKind::Ed25519, "one", None).unwrap();
    let (_, runner) = remote(Some(&format!("# top\ncommand=\"x\" {}\n", one.public_line)));
    connected(&mut t, "alpha", runner);

    t.engine.handle_command(Command::ListAuthorizedKeys { connection: "alpha".into() });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

    let entries = authorized_event(&events).unwrap().as_ref().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].fingerprint.as_str(), entries[0].options.as_str()),
        (one.fingerprint.as_str(), "command=\"x\"")
    );
}

#[tokio::test]
async fn a_server_that_fails_or_sends_binary_or_too_much_gives_a_readable_error() {
    for (answer, wanted) in [
        (
            CommandOutput { stdout: vec![], stderr: b"cat: Permission denied".to_vec(), status: Some(1) },
            "Permission denied",
        ),
        (CommandOutput { stdout: vec![0xff, 0xfe], stderr: vec![], status: Some(0) }, "plain text"),
        (CommandOutput { stdout: vec![b'a'; 70_000], stderr: vec![], status: Some(0) }, "too large"),
    ] {
        let mut t = test_engine();
        let runner = FakeRunner::new();
        runner.respond_with(move |_| Ok(answer.clone()));
        connected(&mut t, "alpha", runner);

        t.engine.handle_command(Command::ListAuthorizedKeys { connection: "alpha".into() });
        let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

        let Err(message) = authorized_event(&events).unwrap() else {
            panic!("an error was expected");
        };
        assert!(message.to_string().contains(wanted), "{message}");
    }
}

struct Stalled;

#[async_trait]
impl CommandRunner for Stalled {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        std::future::pending().await
    }
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_answers_times_out() {
    let mut t = test_engine();
    connected(&mut t, "alpha", Arc::new(Stalled));

    t.engine.handle_command(Command::ListAuthorizedKeys { connection: "alpha".into() });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

    assert!(matches!(authorized_event(&events).unwrap(), Err(message) if message.to_string().contains("too long")));
}

#[tokio::test]
async fn removing_drops_only_the_chosen_key_and_says_how_many() {
    let mut t = test_engine();
    let one = generate(KeyKind::Ed25519, "one", None).unwrap();
    let two = generate(KeyKind::Ed25519, "two", None).unwrap();
    let (state, runner) = remote(Some(&format!("{}\n# keep\n{}\n", one.public_line, two.public_line)));
    connected(&mut t, "alpha", runner);

    t.engine.handle_command(Command::RemoveAuthorizedKey { connection: "alpha".into(), fingerprint: one.fingerprint });
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

    assert_eq!(state.file.lock().unwrap().clone().unwrap(), format!("# keep\n{}\n", two.public_line));
    assert!(events.iter().any(|event| matches!(event, Event::Notice { severity: Severity::Info, .. })));
    assert_eq!(authorized_event(&events).unwrap().as_ref().unwrap().len(), 1);
}

#[tokio::test]
async fn removing_an_unknown_key_writes_nothing() {
    let mut t = test_engine();
    let (state, runner) = remote(Some(&format!("{}\n", public("one"))));
    connected(&mut t, "alpha", runner);

    t.engine
        .handle_command(Command::RemoveAuthorizedKey { connection: "alpha".into(), fingerprint: "SHA256:none".into() });
    pump(&mut t, |events| has(events, |event| matches!(event, Event::AuthorizedKeys { .. }))).await;

    assert_eq!(*state.writes.lock().unwrap(), 0);
}

#[test]
fn the_write_command_carries_the_text_only_as_base64_so_no_content_can_break_the_shell() {
    let hostile = "a'; rm -rf / #\n\"$(reboot)\"`x`\n";

    let command = write_command(hostile);

    assert_eq!(decoded(&command), hostile);
    for piece in ["rm -rf", "reboot", "$(", "`"] {
        assert!(!command.contains(piece), "{piece} leaked into {command}");
    }
    assert!(command.starts_with("umask 077;"));
    assert!(command.contains("chmod 700"));
}

#[test]
fn the_write_command_replaces_the_file_in_place_so_a_symlinked_file_stays_a_link() {
    let command = write_command("x");

    assert!(command.contains("cat \"$t\" > \"$d/authorized_keys\""));
    assert!(!command.contains("mv "));
    assert!(command.contains("rm -f \"$t\"; exit $s"));
}

#[cfg(unix)]
fn sh(home: &std::path::Path, command: &str) -> std::process::Output {
    std::process::Command::new("sh").arg("-c").arg(command).env("HOME", home).output().unwrap()
}

#[cfg(unix)]
#[test]
fn the_commands_work_in_a_real_shell_creating_private_files_and_reading_them_back() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let text = "# note\nssh-ed25519 AAAA key one\n'quoted' \"double\" $HOME `x`\n";

    assert!(sh(home.path(), READ_COMMAND).stdout.is_empty());
    let written = sh(home.path(), &write_command(text));

    assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
    let file = home.path().join(".ssh/authorized_keys");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(home.path().join(".ssh")).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(String::from_utf8(sh(home.path(), READ_COMMAND).stdout).unwrap(), text);
    let leftovers: Vec<_> = std::fs::read_dir(home.path().join(".ssh")).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "the temporary file is removed: {leftovers:?}");
}

#[cfg(unix)]
#[test]
fn a_real_shell_keeps_a_symlinked_file_a_link_and_an_empty_text_empties_the_file() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
    let target = home.path().join("dotfiles-authorized_keys");
    std::fs::write(&target, "old\n").unwrap();
    std::os::unix::fs::symlink(&target, home.path().join(".ssh/authorized_keys")).unwrap();

    assert!(sh(home.path(), &write_command("new\n")).status.success());
    assert!(home.path().join(".ssh/authorized_keys").symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "new\n");
    assert!(sh(home.path(), &write_command("")).status.success());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "");
}

#[cfg(unix)]
#[test]
fn a_real_shell_reports_failure_when_the_ssh_folder_cannot_be_made() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".ssh"), "i am a file").unwrap();

    let written = sh(home.path(), &write_command("x\n"));

    assert!(!written.status.success());
    assert_eq!(std::fs::read_to_string(home.path().join(".ssh")).unwrap(), "i am a file");
}

const PLAIN_PPK: &str = include_str!("../../../../../porthmos-keys/src/import/fixtures/plain_v2.ppk");
const LOCKED_PPK: &str = include_str!("../../../../../porthmos-keys/src/import/fixtures/locked_v2.ppk");
const PPK_FINGERPRINT: &str = "SHA256:eVkCKHnc5RjanBduU2vmOecbFl3M9wOgHdk24INJytY";

fn import(t: &mut TestEngine, path: std::path::PathBuf, name: &str, passphrase: &str) {
    t.engine.handle_command(Command::ImportKey {
        path,
        name: name.into(),
        passphrase: Passphrase::new(passphrase.into()),
    });
}

#[tokio::test]
async fn importing_a_putty_key_writes_an_openssh_pair_and_announces_it() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    let source = t.dir.path().join("work.ppk");
    std::fs::write(&source, PLAIN_PPK).unwrap();

    import(&mut t, source.clone(), "work", "");
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::KeyImported { fingerprint, .. } if fingerprint == PPK_FINGERPRINT))
    );
    let keys = porthmos_keys::local::scan(&home.join(".ssh"));
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].info.fingerprint, PPK_FINGERPRINT);
    assert_eq!(keys[0].private, porthmos_keys::local::PrivateState::Plain);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), PLAIN_PPK, "the original is left alone");
}

#[tokio::test]
async fn a_protected_putty_key_asks_for_its_passphrase_then_stays_protected() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    let source = t.dir.path().join("locked.ppk");
    std::fs::write(&source, LOCKED_PPK).unwrap();

    import(&mut t, source.clone(), "locked", "");
    import(&mut t, source.clone(), "locked", "wrong");
    import(&mut t, source, "locked", "hunter2");
    let events = pump(&mut t, |events| has(events, |event| matches!(event, Event::Keys(_)))).await;

    let failures: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::KeyFailed(message) => Some(message.to_string()),
            _ => None,
        })
        .collect();
    assert!(failures.iter().any(|text| text.contains("Type its passphrase")), "{failures:?}");
    assert!(failures.iter().any(|text| text.contains("doesn't open")), "{failures:?}");
    let keys = porthmos_keys::local::scan(&home.join(".ssh"));
    assert_eq!(keys[0].private, porthmos_keys::local::PrivateState::Encrypted);
}

#[tokio::test]
async fn importing_refuses_bad_names_missing_files_folders_non_keys_and_existing_names() {
    let mut t = test_engine();
    let home = with_home(&mut t);
    let good = generate(KeyKind::Ed25519, "g", None).unwrap();
    let source = t.dir.path().join("id");
    std::fs::write(&source, good.private_openssh.as_bytes()).unwrap();
    let junk = t.dir.path().join("junk");
    std::fs::write(&junk, "hello").unwrap();
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/taken"), "mine").unwrap();

    let (missing, folder) = (t.dir.path().join("missing"), t.dir.path().to_path_buf());
    import(&mut t, source.clone(), "../evil", "");
    import(&mut t, missing, "a", "");
    import(&mut t, folder, "b", "");
    import(&mut t, junk, "c", "");
    import(&mut t, source, "taken", "");
    let events =
        pump(&mut t, |events| events.iter().filter(|event| matches!(event, Event::KeyFailed(_))).count() == 5).await;

    assert!(!events.iter().any(|event| matches!(event, Event::KeyImported { .. })));
    assert_eq!(std::fs::read_to_string(home.join(".ssh/taken")).unwrap(), "mine");
    assert_eq!(std::fs::read_dir(home.join(".ssh")).unwrap().count(), 1);
}

#[tokio::test]
async fn the_import_command_never_shows_its_passphrase_in_debug_output() {
    let command = Command::ImportKey {
        path: "/x".into(),
        name: "n".into(),
        passphrase: Passphrase::new("hunter2-secret".into()),
    };

    assert!(!format!("{command:?}").contains("hunter2"));
}

fn key_file_protocols() -> Vec<Arc<dyn porthmos_vfs::Protocol>> {
    use porthmos_vfs::testing::{FakeFs, FakeProtocol};
    use porthmos_vfs::{ConnectionForm, OptionField, OptionKind};
    let mut ssh_form = ConnectionForm::standard(22);
    ssh_form.options.push(OptionField {
        key: "identity_file",
        label: "Identity file",
        required: false,
        kind: OptionKind::Text { default: "" },
    });
    vec![
        Arc::new(FakeProtocol::new(FakeFs::new()).with_id("sftp").with_form(ssh_form)),
        Arc::new(FakeProtocol::new(FakeFs::new()).with_id("ftp").with_form(ConnectionForm::standard(21))),
    ]
}

fn with_sftp_profile(t: &mut TestEngine, extra: &str) {
    std::fs::create_dir_all(&t.engine.host.paths.config_dir).unwrap();
    std::fs::write(
        t.engine.host.paths.connections_file(),
        format!(
            "[connections.prod]\nprotocol = \"sftp\"\nhost = \"h.example.com\"\nport = 2222\nusername = \"deploy\"\n\
             group = \"work\"\ntags = [\"a\", \"b\"]\nremote_path = \"/srv\"\n{extra}\n\
             [connections.plain]\nprotocol = \"ftp\"\nhost = \"f\"\nusername = \"u\"\n"
        ),
    )
    .unwrap();
    t.engine.host.protocols = key_file_protocols();
}

fn saved(t: &TestEngine, name: &str) -> crate::profiles::ConnectionEntry {
    t.engine.all_profiles().unwrap().into_iter().find(|entry| entry.name == name).unwrap()
}

#[tokio::test]
async fn choosing_a_key_for_a_connection_sets_only_its_identity_file() {
    let mut t = test_engine();
    with_sftp_profile(&mut t, "proxy_jump = \"bastion\"");
    let before = saved(&t, "prod");

    t.engine.handle_command(Command::SetConnectionIdentity {
        connection: "prod".into(),
        path: Some("/home/u/.ssh/work".into()),
    });

    let after = saved(&t, "prod");
    assert_eq!(after.options.get("identity_file").map(String::as_str), Some("/home/u/.ssh/work"));
    let mut expected = before.options.clone();
    expected.insert("identity_file".into(), "/home/u/.ssh/work".into());
    assert_eq!(after.options, expected, "every other option, including the remote path, survives");
    assert_eq!((after.host.as_str(), after.port, after.username.as_str()), ("h.example.com", 2222, "deploy"));
    assert_eq!(
        (after.group.as_deref(), after.tags.as_slice()),
        (Some("work"), ["a".to_string(), "b".to_string()].as_slice())
    );
}

#[tokio::test]
async fn clearing_the_key_removes_the_option_and_keeps_the_rest() {
    let mut t = test_engine();
    with_sftp_profile(&mut t, "identity_file = \"/old\"");

    t.engine.handle_command(Command::SetConnectionIdentity { connection: "prod".into(), path: None });

    let after = saved(&t, "prod");
    assert!(!after.options.contains_key("identity_file"));
    assert_eq!(after.options.get("remote_path").map(String::as_str), Some("/srv"));
}

#[tokio::test]
async fn a_connection_that_does_not_use_key_files_or_does_not_exist_is_refused_and_unchanged() {
    let mut t = test_engine();
    with_sftp_profile(&mut t, "");
    let ftp_before = saved(&t, "plain");
    t.drain();

    t.engine.handle_command(Command::SetConnectionIdentity { connection: "plain".into(), path: Some("/k".into()) });
    t.engine.handle_command(Command::SetConnectionIdentity { connection: "ghost".into(), path: Some("/k".into()) });

    let errors =
        t.drain().into_iter().filter(|event| matches!(event, Event::Notice { severity: Severity::Error, .. })).count();
    assert_eq!(errors, 2);
    assert_eq!(saved(&t, "plain").options, ftp_before.options);
}

#[tokio::test]
async fn choosing_a_key_edits_only_that_option_in_the_file_without_adding_a_port_or_dropping_secret_markers() {
    let mut t = test_engine();
    std::fs::create_dir_all(&t.engine.host.paths.config_dir).unwrap();
    std::fs::write(
        t.engine.host.paths.connections_file(),
        "[connections.prod]\nprotocol = \"sftp\"\nhost = \"h\"\nusername = \"u\"\nin_keyring = [\"password\"]\n\
         [connections.other]\nprotocol = \"sftp\"\nhost = \"o\"\nusername = \"x\"\n",
    )
    .unwrap();
    t.engine.host.protocols = key_file_protocols();
    let before = saved(&t, "other");

    t.engine.handle_command(Command::SetConnectionIdentity { connection: "prod".into(), path: Some("/k".into()) });

    let file = std::fs::read_to_string(t.engine.host.paths.connections_file()).unwrap();
    assert!(!file.contains("port"), "{file}");
    assert!(file.contains("in_keyring"), "{file}");
    assert!(file.contains("identity_file = \"/k\""), "{file}");
    let prod = saved(&t, "prod");
    assert_eq!(prod.in_keyring, ["password"]);
    assert_eq!(saved(&t, "other").options, before.options);
}

#[tokio::test]
async fn a_refused_identity_change_never_announces_success() {
    let mut t = test_engine();
    with_sftp_profile(&mut t, "");
    t.drain();

    t.engine.handle_command(Command::SetConnectionIdentity { connection: "plain".into(), path: Some("/k".into()) });

    assert!(!t.drain().iter().any(|event| matches!(event, Event::Notice { severity: Severity::Info, .. })));
}

use std::path::PathBuf;

use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_core::{
    AuthorizedEntry, Command, ConnectionState, Event, KeyInfo, KeyKind, KeyPrivateState, LocalKey,
    Message as CoreMessage, Severity,
};

use crate::app::Message;
use crate::keys_view::{DraftChange, ServerList};
use crate::modal::Modal;
use crate::shortcuts::Action;
use crate::testing::Harness;
use crate::workspace::Workspace;

fn saved(name: &str, protocol: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        name: name.to_string(),
        protocol: protocol.to_string(),
        host: "h".to_string(),
        port: 22,
        username: "u".to_string(),
        password: None,
        options: Default::default(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

fn key(name: &str) -> LocalKey {
    LocalKey {
        name: name.to_string(),
        private_path: PathBuf::from(name),
        public_line: format!("ssh-ed25519 AAAA{name} {name}"),
        info: KeyInfo { algorithm: "ssh-ed25519".into(), fingerprint: format!("SHA256:{name}"), comment: name.into() },
        private: KeyPrivateState::Plain,
    }
}

fn entry(fingerprint: &str, comment: &str) -> AuthorizedEntry {
    AuthorizedEntry {
        options: String::new(),
        algorithm: "ssh-ed25519".into(),
        fingerprint: fingerprint.into(),
        comment: comment.into(),
    }
}

fn ready() -> Harness {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![saved("alpha", "sftp"), saved("beta", "sftp"), saved("files", "ftp")]));
    harness.feed(Event::Keys(vec![key("id_ed25519"), key("work")]));
    harness.sent();
    harness
}

fn connect(harness: &mut Harness, session: u64, name: &str) {
    harness.feed(Event::ConnectionState { name: name.to_string(), state: ConnectionState::Connected });
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: true });
    harness.sent();
}

#[tokio::test]
async fn an_arriving_list_fills_the_state() {
    let harness = ready();

    assert_eq!(harness.app.keys().keys.len(), 2);
    assert!(harness.app.keys().loaded);
}

#[tokio::test]
async fn generating_validates_first_then_sends_the_command_with_the_passphrase_and_marks_busy() {
    let mut harness = ready();
    harness.press(Message::ActionRequested(Action::GenerateKey));
    harness.sent();
    assert!(matches!(harness.app.modal(), Some(Modal::KeyGenerate { .. })));

    harness.press(Message::KeyDraftChanged(DraftChange::Name("../bad".into())));
    harness.press(Message::ModalAccepted);
    assert!(matches!(harness.app.modal(), Some(Modal::KeyGenerate { problem: Some(_), .. })));
    assert!(harness.sent().is_empty());

    harness.press(Message::KeyDraftChanged(DraftChange::Name("laptop".into())));
    harness.press(Message::KeyDraftChanged(DraftChange::Kind(KeyKind::Rsa3072)));
    harness.press(Message::KeyDraftChanged(DraftChange::Comment("  me@pc  ".into())));
    harness.press(Message::KeyDraftChanged(DraftChange::Passphrase(porthmos_core::Passphrase::new("pw".into()))));
    harness.press(Message::KeyDraftChanged(DraftChange::Confirm(porthmos_core::Passphrase::new("other".into()))));
    harness.press(Message::ModalAccepted);
    assert!(harness.sent().is_empty(), "different passphrases are refused");
    harness.press(Message::KeyDraftChanged(DraftChange::Confirm(porthmos_core::Passphrase::new("pw".into()))));
    harness.press(Message::ModalAccepted);

    assert!(harness.app.modal().is_none());
    assert!(harness.app.keys().generating);
    let sent = harness.sent();
    let [Command::GenerateKey { kind, name, comment, passphrase }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(
        (*kind, name.as_str(), comment.as_str(), passphrase.as_str()),
        (KeyKind::Rsa3072, "laptop", "me@pc", "pw")
    );
    assert!(!format!("{sent:?}").contains("\"pw\""), "{sent:?}");
}

#[tokio::test]
async fn the_suggested_name_avoids_the_keys_already_listed() {
    let mut harness = ready();

    harness.press(Message::KeyGenerateRequested);

    let Some(Modal::KeyGenerate { draft, .. }) = harness.app.modal() else {
        panic!("the form should open");
    };
    assert_eq!(draft.name, "id_ed25519_2");
}

#[tokio::test]
async fn a_second_generate_request_while_one_runs_opens_nothing_and_the_result_clears_the_busy_state() {
    let mut harness = ready();
    harness.press(Message::KeyGenerateRequested);
    harness.press(Message::ModalAccepted);
    assert!(harness.app.keys().generating);

    harness.press(Message::KeyGenerateRequested);
    assert!(harness.app.modal().is_none());
    harness.feed(Event::KeyGenerated { name: "id_ed25519_2".into(), fingerprint: "SHA256:x".into() });

    assert!(!harness.app.keys().generating);
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Info));
}

#[tokio::test]
async fn a_failed_generation_shows_the_reason_as_an_error_and_clears_the_busy_state() {
    let mut harness = ready();
    harness.press(Message::KeyGenerateRequested);
    harness.press(Message::ModalAccepted);

    harness.feed(Event::KeyFailed(CoreMessage::new("already exists")));

    assert!(!harness.app.keys().generating);
    let notice = harness.app.notices().last().unwrap();
    assert_eq!(notice.severity, Severity::Error);
}

#[tokio::test]
async fn copying_the_public_key_gives_a_notice_and_unknown_keys_do_nothing() {
    let mut harness = ready();

    let _ = harness.app.update(Message::KeyCopyPublic("work".into()));
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Info));
    let count = harness.app.notices().len();
    let _ = harness.app.update(Message::KeyCopyPublic("ghost".into()));

    assert_eq!(harness.app.notices().len(), count);
}

#[tokio::test]
async fn installing_needs_a_connected_connection_that_can_run_commands() {
    let mut harness = ready();
    harness.press(Message::KeyInstallRequested("work".into()));
    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Warning));

    connect(&mut harness, 3, "files");
    harness.press(Message::KeyInstallRequested("work".into()));
    assert!(harness.app.modal().is_none(), "ftp can't run commands");
}

#[tokio::test]
async fn installing_asks_which_connection_and_sends_the_public_line_only() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");
    connect(&mut harness, 4, "beta");

    harness.press(Message::KeyInstallRequested("work".into()));
    harness.press(Message::ModalAccepted);
    assert!(matches!(harness.app.modal(), Some(Modal::KeyInstall(_))), "no target chosen yet");
    assert!(harness.sent().is_empty());
    harness.press(Message::KeyInstallTargetChosen("ghost".into()));
    harness.press(Message::ModalAccepted);
    assert!(harness.sent().is_empty());
    harness.press(Message::KeyInstallTargetChosen("beta".into()));
    harness.press(Message::ModalAccepted);

    let sent = harness.sent();
    let [Command::InstallKey { connection, public_line }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!((connection.as_str(), public_line.as_str()), ("beta", "ssh-ed25519 AAAAwork work"));
    assert_eq!(harness.app.keys().server.as_ref().unwrap().connection, "beta");
}

#[tokio::test]
async fn a_single_connected_connection_is_preselected() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");

    harness.press(Message::KeyInstallRequested("work".into()));
    harness.press(Message::ModalAccepted);

    assert!(matches!(harness.sent().as_slice(), [Command::InstallKey { connection, .. }] if connection == "alpha"));
}

#[tokio::test]
async fn choosing_a_server_asks_for_its_keys_and_the_answer_fills_the_panel() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");
    harness.press(Message::KeysViewSelected);
    harness.sent();

    harness.press(Message::KeyServerChosen("alpha".into()));
    assert!(matches!(harness.sent().as_slice(), [Command::ListAuthorizedKeys { connection }] if connection == "alpha"));
    assert!(matches!(harness.app.keys().server.as_ref().unwrap().list, ServerList::Loading));
    harness.feed(Event::AuthorizedKeys { connection: "alpha".into(), outcome: Ok(vec![entry("SHA256:a", "a")]) });
    harness.press(Message::KeyServerRefreshRequested);

    assert!(matches!(&harness.app.keys().server.as_ref().unwrap().list, ServerList::Loading));
    assert!(matches!(harness.sent().as_slice(), [Command::ListAuthorizedKeys { .. }]));
    let _ = crate::view::root(&harness.app);
}

#[tokio::test]
async fn removing_a_server_key_asks_first_and_the_safe_choice_is_the_default() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");
    harness
        .feed(Event::AuthorizedKeys { connection: "alpha".into(), outcome: Ok(vec![entry("SHA256:a", "old laptop")]) });
    harness.sent();

    harness.press(Message::KeyRemoveRequested("SHA256:a".into()));
    assert!(matches!(harness.app.modal(), Some(Modal::ConfirmRemoveKey { .. })));
    harness.press(Message::ModalDeclined);
    assert!(harness.sent().is_empty());
    harness.press(Message::KeyRemoveRequested("SHA256:a".into()));
    harness.press(Message::ModalAccepted);

    assert!(matches!(
        harness.sent().as_slice(),
        [Command::RemoveAuthorizedKey { connection, fingerprint }] if connection == "alpha" && fingerprint == "SHA256:a"
    ));
}

#[tokio::test]
async fn removing_an_entry_that_is_not_listed_opens_nothing() {
    let mut harness = ready();
    harness.press(Message::KeyRemoveRequested("SHA256:zzz".into()));

    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn disconnecting_the_shown_connection_clears_the_server_panel() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");
    harness.press(Message::KeyServerChosen("alpha".into()));
    harness.sent();

    harness.feed(Event::Disconnected { session: 3, name: "alpha".into() });

    assert!(harness.app.keys().server.is_none());
}

#[tokio::test]
async fn installed_and_already_there_are_calm_notices() {
    let mut harness = ready();

    harness.feed(Event::KeyInstalled { connection: "alpha".into(), fingerprint: "SHA256:x".into(), added: true });
    let first = harness.app.notices().last().unwrap().message.to_string();
    harness.feed(Event::KeyInstalled { connection: "alpha".into(), fingerprint: "SHA256:x".into(), added: false });
    let second = harness.app.notices().last().unwrap().message.to_string();

    assert_eq!(first, "Key added to alpha");
    assert_eq!(second, "That key is already on alpha");
}

#[tokio::test]
async fn the_keys_view_builds_in_every_state() {
    let mut harness = ready();
    connect(&mut harness, 3, "alpha");
    harness.press(Message::KeysViewSelected);
    let _ = crate::view::root(&harness.app);
    harness.press(Message::KeyServerChosen("alpha".into()));
    let _ = crate::view::root(&harness.app);
    harness.feed(Event::AuthorizedKeys { connection: "alpha".into(), outcome: Ok(vec![]) });
    let _ = crate::view::root(&harness.app);
    harness.feed(Event::AuthorizedKeys { connection: "alpha".into(), outcome: Err(CoreMessage::new("boom")) });
    let _ = crate::view::root(&harness.app);
    harness.feed(Event::AuthorizedKeys { connection: "alpha".into(), outcome: Ok(vec![entry("SHA256:a", "a")]) });
    let _ = crate::view::root(&harness.app);
    harness.press(Message::KeyGenerateRequested);
    assert!(crate::view::modal_overlay(&harness.app).is_some());
}

#[tokio::test]
async fn importing_opens_a_form_for_the_picked_file_and_sends_the_command_with_the_passphrase() {
    let mut harness = ready();

    harness.press(Message::KeyImportPicked(None));
    assert!(harness.app.modal().is_none());
    harness.press(Message::KeyImportPicked(Some(PathBuf::from("/home/u/laptop.ppk"))));
    let Some(Modal::KeyImport { draft, .. }) = harness.app.modal() else {
        panic!("the form should open");
    };
    assert_eq!(draft.name, "laptop");
    harness.sent();
    harness.press(Message::KeyImportDraftChanged(crate::keys_view::ImportChange::Name("../bad".into())));
    harness.press(Message::ModalAccepted);
    assert!(matches!(harness.app.modal(), Some(Modal::KeyImport { problem: Some(_), .. })));
    assert!(harness.sent().is_empty());
    harness.press(Message::KeyImportDraftChanged(crate::keys_view::ImportChange::Name("work2".into())));
    harness.press(Message::KeyImportDraftChanged(crate::keys_view::ImportChange::Passphrase(
        porthmos_core::Passphrase::new("pw".into()),
    )));
    harness.press(Message::ModalAccepted);

    let sent = harness.sent();
    let [Command::ImportKey { path, name, passphrase }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!((path, name.as_str(), passphrase.as_str()), (&PathBuf::from("/home/u/laptop.ppk"), "work2", "pw"));
    assert!(!format!("{sent:?}").contains("\"pw\""));
}

#[tokio::test]
async fn an_imported_key_is_a_calm_notice() {
    let mut harness = ready();

    harness.feed(Event::KeyImported { name: "work".into(), fingerprint: "SHA256:x".into() });

    let notice = harness.app.notices().last().unwrap();
    assert_eq!(
        (notice.severity, notice.message.to_string().as_str()),
        (Severity::Info, "Key \"work\" imported · SHA256:x")
    );
}

#[tokio::test]
async fn using_a_key_offers_only_saved_connections_that_log_in_with_keys() {
    let mut harness = Harness::new();
    harness.feed(Event::Keys(vec![key("work")]));
    let mut ssh_config = saved("fromconfig", "sftp");
    ssh_config.source = ConnectionSource::SshConfig;
    harness.feed(Event::Profiles(vec![
        saved("alpha", "sftp"),
        saved("files", "ftp"),
        ssh_config,
        saved("beta", "scp"),
    ]));
    harness.sent();

    harness.press(Message::KeyUseRequested("work".into()));
    let Some(Modal::KeyUse(dialog)) = harness.app.modal() else {
        panic!("the dialog should open");
    };
    assert_eq!(dialog.targets, ["alpha", "beta"]);
    harness.press(Message::ModalAccepted);
    assert!(harness.sent().is_empty(), "nothing is chosen yet");
    harness.press(Message::KeyUseTargetChosen("ghost".into()));
    harness.press(Message::KeyUseTargetChosen("beta".into()));
    harness.press(Message::ModalAccepted);

    assert!(matches!(
        harness.sent().as_slice(),
        [Command::SetConnectionIdentity { connection, path: Some(path) }] if connection == "beta" && path == "work"
    ));
}

#[tokio::test]
async fn a_key_with_no_private_file_cannot_be_used_and_no_saved_connection_says_so() {
    let mut harness = Harness::new();
    harness.feed(Event::Keys(vec![key("work")]));

    harness.press(Message::KeyUseRequested("work".into()));
    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Warning));
    harness.press(Message::KeyUseRequested("ghost".into()));

    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn clearing_the_chosen_key_sends_none_and_closes_the_dialog() {
    let mut harness = ready();
    harness.press(Message::KeyUseRequested("work".into()));
    harness.press(Message::KeyIdentityCleared);
    assert!(harness.app.modal().is_some(), "needs a connection first");
    harness.press(Message::KeyUseTargetChosen("alpha".into()));
    harness.sent();

    harness.press(Message::KeyIdentityCleared);

    assert!(harness.app.modal().is_none());
    assert!(matches!(
        harness.sent().as_slice(),
        [Command::SetConnectionIdentity { connection, path: None }] if connection == "alpha"
    ));
}

#[tokio::test]
async fn the_import_action_starts_a_file_pick() {
    let mut harness = ready();

    let _ = harness.app.update(Message::ActionRequested(Action::ImportKey));

    assert!(harness.app.modal().is_none(), "the form opens after a file is picked");
}

#[test]
fn the_keys_view_asks_for_keys() {
    let mut harness = Harness::new();
    harness.sent();

    harness.press(Message::ActionRequested(Action::ShowKeys));

    assert_eq!(harness.app.workspace(), Workspace::Keys);
    assert_eq!(harness.sent(), [Command::ListKeys]);
}

#[test]
fn the_server_list_starts_on_the_connected_server_and_keeps_a_chosen_one() {
    let mut harness = ready();
    for (session, name) in [(3, "alpha"), (4, "beta")] {
        harness.feed(Event::ConnectionState { name: name.into(), state: ConnectionState::Connected });
        harness.feed(Event::Connected { session, name: name.into(), shell_available: false });
    }
    harness.sent();

    harness.press(Message::ActionRequested(Action::ShowKeys));

    let chosen = harness.app.keys().server.as_ref().map(|server| server.connection.clone()).unwrap();
    assert!(harness.sent().contains(&Command::ListAuthorizedKeys { connection: chosen.clone() }));

    harness.press(Message::KeyServerChosen("alpha".into()));
    harness.sent();
    harness.press(Message::KeysViewSelected);

    assert_eq!(harness.sent(), [Command::ListKeys]);
}

use std::path::PathBuf;

use porthmos_core::{AuthorizedEntry, KeyInfo, KeyKind, KeyNameProblem, KeyPrivateState, LocalKey, Message};

use super::{DraftChange, DraftProblem, InstallDialog, KeyDraft, KeysState, ServerList, problem_text, suggest_name};

fn key(name: &str) -> LocalKey {
    LocalKey {
        name: name.to_string(),
        private_path: PathBuf::from(name),
        public_line: format!("ssh-ed25519 AAAA {name}"),
        info: KeyInfo { algorithm: "ssh-ed25519".into(), fingerprint: format!("SHA256:{name}"), comment: name.into() },
        private: KeyPrivateState::Plain,
    }
}

fn entry(fingerprint: &str) -> AuthorizedEntry {
    AuthorizedEntry {
        options: String::new(),
        algorithm: "ssh-ed25519".into(),
        fingerprint: fingerprint.into(),
        comment: String::new(),
    }
}

#[test]
fn the_suggested_name_skips_the_ones_already_taken() {
    assert_eq!(suggest_name(&[]), "id_ed25519");
    assert_eq!(suggest_name(&[key("id_ed25519")]), "id_ed25519_2");
    assert_eq!(suggest_name(&[key("id_ed25519"), key("id_ed25519_2")]), "id_ed25519_3");
    assert_eq!(suggest_name(&[key("other")]), "id_ed25519");
}

#[test]
fn a_fresh_draft_is_valid_and_unencrypted() {
    let draft = KeyDraft::new(&[]);

    assert_eq!(draft.problem(), None);
    assert!(!draft.encrypted());
    assert_eq!(draft.kind, KeyKind::Ed25519);
}

#[test]
fn a_bad_name_or_two_different_passphrases_are_problems_with_readable_text() {
    let mut draft = KeyDraft::new(&[]);

    draft.apply(DraftChange::Name("../x".into()));
    assert_eq!(draft.problem(), Some(DraftProblem::Name(KeyNameProblem::BadCharacter)));
    draft.apply(DraftChange::Name("ok".into()));
    draft.apply(DraftChange::Passphrase(porthmos_core::Passphrase::new("one".into())));
    assert_eq!(draft.problem(), Some(DraftProblem::Mismatch));
    draft.apply(DraftChange::Confirm(porthmos_core::Passphrase::new("one".into())));
    assert_eq!(draft.problem(), None);
    assert!(draft.encrypted());
    for problem in [DraftProblem::Mismatch, DraftProblem::Name(KeyNameProblem::Empty)] {
        assert!(!problem_text(&problem).trim().is_empty());
    }
}

#[test]
fn the_debug_form_of_a_draft_never_shows_a_passphrase() {
    let mut draft = KeyDraft::new(&[]);
    draft.apply(DraftChange::Passphrase(porthmos_core::Passphrase::new("hunter2-secret".into())));
    draft.apply(DraftChange::Confirm(porthmos_core::Passphrase::new("hunter2-secret".into())));

    let shown = format!("{draft:?} {:?}", DraftChange::Name("n".into()));

    assert!(!shown.contains("hunter2"), "{shown}");
}

#[test]
fn the_install_dialog_picks_the_only_target_or_the_preferred_one() {
    let one = InstallDialog::new(key("k"), vec!["alpha".into()], None);
    let many = InstallDialog::new(key("k"), vec!["alpha".into(), "beta".into()], None);
    let preferred = InstallDialog::new(key("k"), vec!["alpha".into(), "beta".into()], Some("beta"));
    let stale = InstallDialog::new(key("k"), vec!["alpha".into(), "beta".into()], Some("gone"));

    assert_eq!(one.chosen.as_deref(), Some("alpha"));
    assert!(one.can_install());
    assert!(!many.can_install());
    assert_eq!(preferred.chosen.as_deref(), Some("beta"));
    assert!(!stale.can_install());
}

#[test]
fn the_list_of_keys_replaces_the_old_one_and_marks_the_state_loaded() {
    let mut state = KeysState::default();
    assert!(!state.loaded);

    state.apply_keys(vec![key("a"), key("b")]);
    state.apply_keys(vec![key("c")]);

    assert!(state.loaded);
    assert_eq!(state.keys.len(), 1);
    assert!(state.find("c").is_some() && state.find("a").is_none());
}

#[test]
fn the_server_panel_follows_the_chosen_connection_and_ignores_others() {
    let mut state = KeysState::default();

    state.show_server("alpha");
    assert!(matches!(state.server.as_ref().unwrap().list, ServerList::Loading));
    state.apply_server("beta", Ok(vec![entry("x")]));
    assert!(matches!(state.server.as_ref().unwrap().list, ServerList::Loading));
    state.apply_server("alpha", Ok(vec![entry("x")]));
    assert!(matches!(&state.server.as_ref().unwrap().list, ServerList::Loaded(rows) if rows.len() == 1));
    state.apply_server("alpha", Err(Message::new("boom")));
    assert!(matches!(state.server.as_ref().unwrap().list, ServerList::Failed(_)));
    state.forget_server("beta");
    assert!(state.server.is_some());
    state.forget_server("alpha");
    assert!(state.server.is_none());
}

#[test]
fn a_result_for_a_connection_nobody_chose_yet_opens_the_panel() {
    let mut state = KeysState::default();

    state.apply_server("alpha", Ok(vec![entry("x")]));

    assert_eq!(state.server.as_ref().unwrap().connection, "alpha");
}

#[test]
fn an_imported_files_name_is_made_safe_and_unique() {
    use super::name_from_file;
    use std::path::Path;

    assert_eq!(name_from_file(Path::new("/x/work.ppk"), &[]), "work");
    assert_eq!(name_from_file(Path::new("/x/my key (old).ppk"), &[]), "my_key__old_");
    assert_eq!(name_from_file(Path::new("/x/work.ppk"), &[key("work")]), "work_2");
    assert_eq!(name_from_file(Path::new("/x/.hidden"), &[]), "hidden");
    assert_eq!(name_from_file(Path::new("/x/---"), &[]), "id_ed25519");
    assert_eq!(name_from_file(Path::new("/x/\u{3b1}\u{3b2}.ppk"), &[]), "__");
    assert_eq!(name_from_file(Path::new("/"), &[]), "id_ed25519");
}

#[test]
fn an_import_draft_checks_only_the_name_and_hides_its_passphrase_from_debug() {
    use super::{ImportChange, ImportDraft};
    let mut draft = ImportDraft::new(PathBuf::from("/x/a.ppk"), &[]);

    assert!(draft.is_putty());
    draft.apply(ImportChange::Name("../x".into()));
    assert!(draft.problem().is_some());
    draft.apply(ImportChange::Name("ok".into()));
    draft.apply(ImportChange::Passphrase(porthmos_core::Passphrase::new("hunter2-secret".into())));

    assert_eq!(draft.problem(), None);
    assert!(!format!("{draft:?} {:?}", ImportChange::Name("n".into())).contains("hunter2"));
    assert!(!ImportDraft::new(PathBuf::from("/x/id_rsa"), &[]).is_putty());
}

#[test]
fn no_message_that_carries_a_typed_passphrase_prints_it() {
    use super::{DraftChange, ImportChange};
    use crate::app::Message;
    use porthmos_core::Passphrase;

    let secret = || Passphrase::new("hunter2-secret".into());
    let shown = [
        format!("{:?}", DraftChange::Passphrase(secret())),
        format!("{:?}", DraftChange::Confirm(secret())),
        format!("{:?}", ImportChange::Passphrase(secret())),
        format!("{:?}", Message::KeyDraftChanged(DraftChange::Passphrase(secret()))),
        format!("{:?}", Message::KeyImportDraftChanged(ImportChange::Passphrase(secret()))),
    ];

    for text in shown {
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("redacted"), "{text}");
    }
}

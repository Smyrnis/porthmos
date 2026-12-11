use super::{accept_title, note_key, title};
use crate::keys_view::{DraftChange, KeyDraft};

#[test]
fn the_note_warns_about_a_missing_passphrase_and_about_a_forgotten_one() {
    let mut draft = KeyDraft::new(&[]);
    assert_eq!(note_key(&draft), "gui.keys.note_plain");

    draft.apply(DraftChange::Passphrase(porthmos_core::Passphrase::new("x".into())));

    assert_eq!(note_key(&draft), "gui.keys.note_encrypted");
    assert_eq!((title().as_str(), accept_title().as_str()), ("Generate SSH key", "Generate"));
}

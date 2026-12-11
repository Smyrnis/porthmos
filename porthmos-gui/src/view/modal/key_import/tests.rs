use std::path::PathBuf;

use super::{accept_title, note_key, title};
use crate::keys_view::ImportDraft;

#[test]
fn the_note_explains_putty_keys_only_for_ppk_files() {
    let putty = ImportDraft::new(PathBuf::from("/x/work.PPK"), &[]);
    let other = ImportDraft::new(PathBuf::from("/x/id_rsa"), &[]);

    assert_eq!(note_key(&putty), "gui.keys.note_import_putty");
    assert_eq!(note_key(&other), "gui.keys.note_import_openssh");
    assert_eq!((title().as_str(), accept_title().as_str()), ("Import SSH key", "Import"));
}

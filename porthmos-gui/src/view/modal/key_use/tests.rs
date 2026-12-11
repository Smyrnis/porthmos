use std::path::PathBuf;

use porthmos_core::{KeyInfo, KeyPrivateState, LocalKey};

use super::{accept_title, title};
use crate::keys_view::InstallDialog;

#[test]
fn the_title_names_the_key_and_the_button_says_use_key() {
    let key = LocalKey {
        name: "work".into(),
        private_path: PathBuf::from("/h/.ssh/work"),
        public_line: "ssh-ed25519 AAAA".into(),
        info: KeyInfo { algorithm: "ssh-ed25519".into(), fingerprint: "SHA256:x".into(), comment: String::new() },
        private: KeyPrivateState::Plain,
    };

    assert_eq!(title(&InstallDialog::new(key, vec![], None)), "Use \"work\" for a connection");
    assert_eq!(accept_title(), "Use key");
}

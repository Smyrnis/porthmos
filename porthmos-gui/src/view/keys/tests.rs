use porthmos_core::KeyPrivateState;
use porthmos_core::theme::ColorScheme;

use super::{private_color, private_note};
use crate::theme::{ThemeSettings, palette_for};

#[test]
fn every_private_state_has_its_own_words_so_colour_never_carries_the_meaning_alone() {
    let notes: Vec<String> =
        [KeyPrivateState::Plain, KeyPrivateState::Encrypted, KeyPrivateState::Missing, KeyPrivateState::OtherFormat]
            .into_iter()
            .map(private_note)
            .collect();

    let mut sorted = notes.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), notes.len(), "{notes:?}");
    assert!(notes.iter().all(|note| !note.trim().is_empty()));
}

#[test]
fn a_passphrase_uses_the_ok_role_and_the_others_stay_quiet_in_every_scheme() {
    for scheme in [ColorScheme::dark(), ColorScheme::light(), ColorScheme::high_contrast()] {
        let palette = palette_for(&ThemeSettings::default().with_scheme(scheme));
        assert_eq!(private_color(KeyPrivateState::Encrypted, &palette), palette.ok);
        assert_eq!(private_color(KeyPrivateState::Plain, &palette), palette.fg_muted);
        assert_eq!(private_color(KeyPrivateState::Missing, &palette), palette.fg_dim);
    }
}

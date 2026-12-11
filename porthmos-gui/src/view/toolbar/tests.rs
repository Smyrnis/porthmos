use super::{more_keys, shows_labels};

#[test]
fn the_more_menu_shows_the_keys_of_an_action_that_has_them() {
    let shortcuts = crate::shortcuts::Shortcuts::default();

    assert_eq!(
        more_keys(&shortcuts, crate::menus::MoreItem::Palette).as_deref(),
        Some(crate::shortcuts::platform_label("Ctrl+K").as_str())
    );
    assert_eq!(more_keys(&shortcuts, crate::menus::MoreItem::Reopen), None);
}

#[test]
fn a_narrow_toolbar_drops_its_labels() {
    assert!(shows_labels(1200.0));
    assert!(!shows_labels(700.0));
}

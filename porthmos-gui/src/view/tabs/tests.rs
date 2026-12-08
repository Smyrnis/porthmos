use iced::Background;

use super::tab_face;
use crate::theme::{ThemeSettings, palette_for};
use crate::view::radius;

#[test]
fn the_active_tab_is_a_soft_fill_and_the_others_are_bare() {
    let palette = palette_for(&ThemeSettings::default());

    let active = tab_face(&palette, true);

    assert_eq!(active.background, Some(Background::Color(palette.row_focus_inactive)));
    assert_eq!(active.border.radius, radius::CONTROL.into());
    assert_eq!(tab_face(&palette, false).background, None);
}

#[test]
fn the_more_menu_shows_the_keys_of_an_action_that_has_them() {
    let shortcuts = crate::shortcuts::Shortcuts::default();

    assert_eq!(super::more_keys(&shortcuts, crate::menus::MoreItem::Palette).as_deref(), Some("Ctrl+P"));
    assert_eq!(super::more_keys(&shortcuts, crate::menus::MoreItem::Reopen), None);
}

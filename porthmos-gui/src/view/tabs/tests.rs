use iced::Background;

use super::tab_face;
use crate::theme::{Palette, ThemeSettings};
use crate::view::radius;

#[test]
fn the_active_tab_is_a_soft_fill_and_the_others_are_bare() {
    let palette = Palette::new(&ThemeSettings::default());

    let active = tab_face(&palette, true);

    assert_eq!(active.background, Some(Background::Color(palette.row_focus_inactive)));
    assert_eq!(active.border.radius, radius::CONTROL.into());
    assert_eq!(tab_face(&palette, false).background, None);
}

use iced::{Background, Color};

use super::face;

#[test]
fn a_filled_mark_and_a_hollow_one_differ_by_shape_and_not_only_by_colour() {
    assert_eq!(face(Color::WHITE, true).background, Some(Background::Color(Color::WHITE)));
    assert_eq!(face(Color::WHITE, false).background, None);
    assert_eq!(face(Color::WHITE, false).border.color, Color::WHITE);
    assert_eq!(face(Color::WHITE, false).border.width, 1.0);
}

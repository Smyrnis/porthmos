use iced::{Background, Color};
use porthmos_core::EnvironmentTier;

use super::{badge_color, chip_face, chip_text};
use crate::theme::{Palette, ThemeSettings, palette_for};
use crate::view::radius;

fn palette() -> Palette {
    palette_for(&ThemeSettings::default())
}

#[test]
fn each_tier_is_a_word_in_sentence_case() {
    assert_eq!(chip_text(EnvironmentTier::Prod), "Production");
    assert_eq!(chip_text(EnvironmentTier::Staging), "Staging");
    assert_eq!(chip_text(EnvironmentTier::Dev), "Dev");
}

#[test]
fn production_is_the_only_tier_drawn_in_the_warning_colour() {
    let palette = palette();
    assert_eq!(badge_color(EnvironmentTier::Prod, &palette), palette.warn);
    assert_eq!(badge_color(EnvironmentTier::Staging, &palette), palette.fg_muted);
    assert_eq!(badge_color(EnvironmentTier::Dev, &palette), palette.fg_dim);
}

#[test]
fn a_chip_is_a_faint_tint_of_its_colour_without_a_border() {
    let color = Color::from_rgb8(10, 20, 30);

    let style = chip_face(color);

    assert_eq!(style.background, Some(Background::Color(color.scale_alpha(0.14))));
    assert_eq!(style.border.width, 0.0);
    assert_eq!(style.border.radius, radius::CONTROL.into());
}

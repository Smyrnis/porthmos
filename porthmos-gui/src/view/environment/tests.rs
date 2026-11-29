use porthmos_core::EnvironmentTier;

use super::{badge_color, badge_text};
use crate::theme::{Palette, ThemeSettings};

fn palette() -> Palette {
    Palette::new(&ThemeSettings::default())
}

#[test]
fn each_tier_has_its_own_short_word() {
    assert_eq!(badge_text(EnvironmentTier::Dev), "DEV");
    assert_eq!(badge_text(EnvironmentTier::Staging), "STAGING");
    assert_eq!(badge_text(EnvironmentTier::Prod), "PROD");
}

#[test]
fn production_is_the_only_tier_drawn_in_the_error_colour() {
    let palette = palette();
    assert_eq!(badge_color(EnvironmentTier::Prod, &palette), palette.err);
    assert_ne!(badge_color(EnvironmentTier::Staging, &palette), palette.err);
    assert_ne!(badge_color(EnvironmentTier::Dev, &palette), palette.err);
    assert_ne!(badge_color(EnvironmentTier::Dev, &palette), badge_color(EnvironmentTier::Staging, &palette));
}

use iced::widget::container;
use iced::{Background, Border, Color, Element, Padding};
use porthmos_core::EnvironmentTier;
use porthmos_core::i18n;

use super::{label, radius};
use crate::app::Message;
use crate::theme::Palette;

const CHIP_TINT: f32 = 0.14;
const CHIP_PADDING: Padding = Padding { top: 0.0, right: 6.0, bottom: 0.0, left: 6.0 };

pub fn chip_text(tier: EnvironmentTier) -> String {
    let key = match tier {
        EnvironmentTier::Prod => "gui.environment.prod",
        EnvironmentTier::Staging => "gui.environment.staging",
        EnvironmentTier::Dev => "gui.environment.dev",
    };
    i18n::text(key)
}

pub fn badge_color(tier: EnvironmentTier, palette: &Palette) -> Color {
    match tier {
        EnvironmentTier::Prod => palette.warn,
        EnvironmentTier::Staging => palette.fg_muted,
        EnvironmentTier::Dev => palette.fg_dim,
    }
}

pub fn chip_face(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(color.scale_alpha(CHIP_TINT))),
        border: Border { radius: radius::CONTROL.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn badge<'a>(tier: EnvironmentTier, palette: &Palette) -> Element<'a, Message> {
    let color = badge_color(tier, palette);
    container(label(chip_text(tier), color)).padding(CHIP_PADDING).style(move |_| chip_face(color)).into()
}

#[cfg(test)]
mod tests;

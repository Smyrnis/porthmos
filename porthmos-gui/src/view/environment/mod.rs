use iced::widget::container;
use iced::{Border, Color, Element, Padding};
use porthmos_core::EnvironmentTier;

use super::bold_label;
use crate::app::Message;
use crate::theme::Palette;

const BADGE_RADIUS: f32 = 4.0;
const BADGE_PADDING: Padding = Padding { top: 0.0, right: 4.0, bottom: 0.0, left: 4.0 };

pub fn badge_text(tier: EnvironmentTier) -> &'static str {
    tier.badge()
}

pub fn badge_color(tier: EnvironmentTier, palette: &Palette) -> Color {
    match tier {
        EnvironmentTier::Prod => palette.err,
        EnvironmentTier::Staging => palette.accent,
        EnvironmentTier::Dev => palette.fg_dim,
    }
}

pub fn badge<'a>(tier: EnvironmentTier, palette: &Palette) -> Element<'a, Message> {
    let color = badge_color(tier, palette);
    container(bold_label(badge_text(tier), color))
        .padding(BADGE_PADDING)
        .style(move |_| container::Style {
            border: Border { color, width: 1.0, radius: BADGE_RADIUS.into() },
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests;

use iced::widget::{column, container};
use iced::{Element, Length};
use porthmos_core::i18n::label as tr;

use super::{bold_label, filled, label};
use crate::app::{App, Message};

pub fn empty_text(saved: usize) -> Option<String> {
    (saved == 0).then(|| tr("No saved connections yet"))
}

pub fn panel(app: &App, width: f32) -> Element<'_, Message> {
    let palette = app.palette();
    let title = container(bold_label(tr("Connections"), palette.fg_muted)).padding([8.0, 10.0]);
    let list: Element<'_, Message> = match empty_text(app.manager().entries().len()) {
        Some(text) => container(label(text, palette.fg_dim)).padding([0.0, 10.0]).into(),
        None => super::connections::list(app, true),
    };
    container(column![title, list])
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .clip(true)
        .style(filled(palette.window))
        .into()
}

#[cfg(test)]
mod tests;

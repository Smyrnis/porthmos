use iced::widget::container;
use iced::{Element, Length};
use porthmos_core::i18n::label as tr;

use super::filled;
use crate::app::{App, Message};

pub fn empty_text(saved: usize) -> Option<String> {
    (saved == 0).then(|| tr("No saved connections yet"))
}

pub fn panel(app: &App, width: f32) -> Element<'_, Message> {
    let content = super::settings::side(app).unwrap_or_else(|| super::connections::side(app));
    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .clip(true)
        .style(filled(app.palette().window))
        .into()
}

#[cfg(test)]
mod tests;

use iced::widget::{column, container, scrollable};
use iced::{Element, Length};
use porthmos_core::i18n::label as tr;

use super::button::nav_item;
use super::rail::Rail;
use super::spacing::{MD, SM};
use super::{bold_label, filled};
use crate::app::{App, Message};
use crate::workspace::{HealthSection, Workspace};

pub fn empty_text(saved: usize) -> Option<String> {
    (saved == 0).then(|| tr("No saved connections yet"))
}

fn health(app: &App, chosen: HealthSection) -> Element<'_, Message> {
    let palette = app.palette();
    let heading = container(bold_label(Rail::Health.title(), palette.fg_muted)).padding([SM, MD]);
    let mut entries = column![heading].spacing(2);
    for section in HealthSection::ALL {
        let press = Message::HealthSectionChosen(section);
        entries = entries.push(nav_item(&section.title(), section == chosen, press, palette));
    }
    scrollable(container(entries).padding(SM)).style(super::scroll::style(palette)).into()
}

pub fn panel(app: &App, width: f32) -> Element<'_, Message> {
    let content = match app.workspace() {
        Workspace::Health(section) => health(app, section),
        _ => super::settings::side(app).unwrap_or_else(|| super::connections::side(app)),
    };
    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .clip(true)
        .style(filled(app.palette().window))
        .into()
}

#[cfg(test)]
mod tests;

use iced::widget::{column, container, scrollable};
use iced::{Element, Length};
use porthmos_core::ResourceKind;
use porthmos_core::i18n::label as tr;

use super::button::{nav_item, nested_nav_item};
use super::rail::Rail;
use super::spacing::{MD, SM, XXS};
use super::{bold_label, filled};
use crate::app::{App, Message};
use crate::workspace::{HealthSection, Workspace};

pub fn empty_text(saved: usize) -> Option<String> {
    (saved == 0).then(|| tr("No saved connections yet"))
}

pub fn docker_pages() -> [(String, ResourceKind); 4] {
    [
        (tr("Images"), ResourceKind::Images),
        (tr("Volumes"), ResourceKind::Volumes),
        (tr("Networks"), ResourceKind::Networks),
        (tr("Compose"), ResourceKind::Projects),
    ]
}

fn health(app: &App, chosen: HealthSection) -> Element<'_, Message> {
    let palette = app.palette();
    let heading = container(bold_label(Rail::Health.title(), palette.fg_muted)).padding([SM, MD]);
    let mut entries = column![heading].spacing(XXS);
    let kind = app.containers().docker.kind;
    for section in HealthSection::ALL {
        let nested = section == chosen && section == HealthSection::Containers;
        let press = if nested { Message::DockerViewChosen(None) } else { Message::HealthSectionChosen(section) };
        let selected = section == chosen && !(nested && kind.is_some());
        entries = entries.push(nav_item(&section.title(), selected, press, palette));
        if nested {
            for (title, resource) in docker_pages() {
                let press = Message::DockerViewChosen(Some(resource));
                entries = entries.push(nested_nav_item(&title, kind == Some(resource), press, palette));
            }
        }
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

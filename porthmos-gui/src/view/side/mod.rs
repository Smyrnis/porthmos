use iced::widget::{Column, column, container, scrollable, space};
use iced::{Element, Length};
use porthmos_core::ResourceKind;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;

use super::button::{nav_item, nested_nav_item};
use super::rail::Rail;
use super::spacing::{MD, SM, XS};
use super::{bold_label, filled};
use crate::app::{App, Message};
use crate::shortcuts::Action;
use crate::theme::Palette;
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

fn heading<'a>(rail: Rail, palette: &Palette) -> Column<'a, Message> {
    column![container(bold_label(rail.title(), palette.fg_muted)).padding([SM, MD])].spacing(XS)
}

pub fn page_title(workspace: Workspace) -> String {
    i18n::text(match workspace {
        Workspace::Connections => "gui.rail.saved",
        Workspace::Tunnels => "gui.rail.tunnels",
        Workspace::Keys => "gui.rail.keys",
        Workspace::Logs => "gui.rail.logs",
        Workspace::Snippets => "gui.rail.snippets",
        Workspace::Transfers => "gui.rail.transfers",
        Workspace::Audit => "gui.rail.audit",
        Workspace::Files | Workspace::Health(_) | Workspace::Settings | Workspace::Search | Workspace::Feature(..) => {
            "gui.rail.files"
        }
    })
}

fn entry<'a>(app: &App, view: Workspace, action: Action) -> Element<'a, Message> {
    let title = if view == Workspace::Tunnels { app.tunnels_tab_label() } else { page_title(view) };
    nav_item(&title, app.workspace() == view, Message::ActionRequested(action), app.palette())
}

/// The built-in entries of a group with the plugged-in features' entries among them, ordered by priority.
fn with_features<'a>(
    app: &App, group: crate::features::RailGroup, mut entries: Vec<(u8, Element<'a, Message>)>,
) -> Vec<Element<'a, Message>> {
    for (id, rail) in app.features().rail_entries().into_iter().filter(|(_, rail)| rail.group == group) {
        let shown = app.workspace() == Workspace::Feature(id, group);
        let press = Message::ActionRequested(Action::Feature(id, rail.action));
        entries.push((rail.priority, nav_item(&rail.title, shown, press, app.palette())));
    }
    entries.sort_by_key(|(priority, _)| *priority);
    entries.into_iter().map(|(_, entry)| entry).collect()
}

fn server(app: &App) -> Column<'_, Message> {
    let palette = app.palette();
    let mut entries = heading(Rail::Server, palette);
    let kind = app.containers().docker.kind;
    let chosen = match app.workspace() {
        Workspace::Health(section) => Some(section),
        _ => None,
    };
    for section in HealthSection::ALL {
        let nested = chosen == Some(section) && section == HealthSection::Containers;
        let press = if nested { Message::DockerViewChosen(None) } else { Message::HealthSectionChosen(section) };
        let selected = chosen == Some(section) && !(nested && kind.is_some());
        entries = entries.push(nav_item(&section.title(), selected, press, palette));
        if nested {
            for (title, resource) in docker_pages() {
                let press = Message::DockerViewChosen(Some(resource));
                entries = entries.push(nested_nav_item(&title, kind == Some(resource), press, palette));
            }
        }
    }
    let entries = entries.push(entry(app, Workspace::Logs, Action::ShowLogs)).push(entry(
        app,
        Workspace::Snippets,
        Action::ShowSnippets,
    ));
    with_features(app, crate::features::RailGroup::Server, Vec::new()).into_iter().fold(entries, Column::push)
}

pub fn panel(app: &App, width: f32) -> Element<'_, Message> {
    let palette = app.palette();
    let entries = match Rail::of(app.workspace()) {
        Some(Rail::Connections) => {
            let own = vec![
                (0, entry(app, Workspace::Connections, Action::ShowConnections)),
                (10, entry(app, Workspace::Tunnels, Action::ShowTunnels)),
                (20, entry(app, Workspace::Keys, Action::ShowKeys)),
            ];
            let listed = with_features(app, crate::features::RailGroup::Connections, own);
            Some(listed.into_iter().fold(heading(Rail::Connections, palette), Column::push))
        }
        Some(Rail::Server) => Some(server(app)),
        Some(Rail::Activity) => {
            let own = vec![
                (0, entry(app, Workspace::Transfers, Action::ShowActivity)),
                (10, entry(app, Workspace::Audit, Action::ShowAudit)),
            ];
            let listed = with_features(app, crate::features::RailGroup::Activity, own);
            Some(listed.into_iter().fold(heading(Rail::Activity, palette), Column::push))
        }
        _ => None,
    };
    let content: Element<'_, Message> = match entries {
        Some(entries) => scrollable(container(entries).padding(SM)).style(super::scroll::style(palette)).into(),
        None => super::settings::side(app).unwrap_or_else(|| space().into()),
    };
    container(content).width(Length::Fixed(width)).height(Length::Fill).clip(true).style(filled(palette.window)).into()
}

#[cfg(test)]
mod tests;

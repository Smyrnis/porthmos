use iced::widget::{column, container, mouse_area, row, scrollable};
use iced::{Alignment, Color, Element, Length, alignment};
use porthmos_core::edit::printable;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{Privilege, Resource, ResourceKind, ResourceList, ResourceVerb};
use porthmos_ui::MONO;

use super::button::{Look, hinted, hinted_if, text_button};
use super::spacing::{MD, SM};
use super::text_fit::{fit, full_text_hint};
use super::{bold_label, filled, hairline_across, hairline_down, label, wrapped_label};
use crate::app::{App, Message};
use crate::docker_view::{DockerPane, cells, detail_lines, headings, question, verb_text, verbs};
use crate::geometry::ROW_HEIGHT;
use crate::theme::Palette;

const TABLE_SHARE: Length = Length::FillPortion(3);
const DETAIL_SHARE: Length = Length::FillPortion(2);
const FIRST_SHARE: Length = Length::FillPortion(3);
const OTHER_SHARE: Length = Length::FillPortion(2);
const LABEL_WIDTH: f32 = 168.0;
const CELL_CELLS: usize = 40;

pub fn question_body<'a>(
    kind: ResourceKind, verb: ResourceVerb, name: &str, privilege: Privilege, palette: &Palette,
) -> Element<'a, Message> {
    let asked = question(kind, verb, &fit(&printable(name), CELL_CELLS));
    let mut content = column![wrapped_label(asked, palette.fg)].spacing(SM);
    if privilege == Privilege::Sudo {
        content = content.push(wrapped_label(i18n::text("gui.containers.runs_with_sudo"), palette.fg_dim));
    }
    content.into()
}

pub fn prune_body<'a>(kind: ResourceKind, privilege: Privilege, palette: &Palette) -> Element<'a, Message> {
    let key = match kind {
        ResourceKind::Images => "gui.docker.prune_images",
        ResourceKind::Volumes => "gui.docker.prune_volumes",
        _ => "gui.docker.prune_networks",
    };
    let mut content = column![wrapped_label(i18n::text(key), palette.fg)].spacing(SM);
    if privilege == Privilege::Sudo {
        content = content.push(wrapped_label(i18n::text("gui.containers.runs_with_sudo"), palette.fg_dim));
    }
    content.into()
}

pub fn prune_title(kind: ResourceKind) -> String {
    match kind {
        ResourceKind::Images => tr("Remove unused images"),
        ResourceKind::Volumes => tr("Remove unused volumes"),
        ResourceKind::Networks | ResourceKind::Projects => tr("Remove unused networks"),
    }
}

fn toolbar<'a>(kind: ResourceKind, palette: &Palette) -> Element<'a, Message> {
    let mut bar = row![].spacing(SM);
    let input = match kind {
        ResourceKind::Images => Some(tr("Pull image\u{2026}")),
        ResourceKind::Projects => Some(tr("Bring up from a file\u{2026}")),
        _ => None,
    };
    if let Some(title) = input {
        bar = bar.push(text_button(&title, Some(Message::DockerInputRequested), Look::Normal, palette));
    }
    if kind != ResourceKind::Projects {
        let press = Some(Message::DockerPruneRequested);
        bar = bar.push(text_button(&tr("Remove unused\u{2026}"), press, Look::Normal, palette));
    }
    container(bar.wrap()).padding([SM, MD]).into()
}

fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

fn line<'a>(texts: Vec<String>, color: Color, hints: bool, palette: &Palette) -> Element<'a, Message> {
    let mut line = row![].spacing(SM).align_y(Alignment::Center);
    for (index, text) in texts.into_iter().enumerate() {
        let width = if index == 0 { FIRST_SHARE } else { OTHER_SHARE };
        let shown = label(fit(&text, CELL_CELLS), color).wrapping(iced::widget::text::Wrapping::None);
        let cell = container(shown).width(width).clip(true).into();
        let hint = full_text_hint(&text, CELL_CELLS).filter(|_| hints);
        line = line.push(hinted_if(cell, hint, iced::widget::tooltip::Position::Top, palette));
    }
    line.into()
}

fn resource_row<'a>(
    kind: ResourceKind, resource: &Resource, selected: bool, palette: &Palette,
) -> Element<'a, Message> {
    let color = if selected { palette.fg_focus } else { palette.fg };
    let background = if selected { palette.row_focus } else { palette.bg };
    mouse_area(
        container(line(cells(kind, resource), color, true, palette))
            .padding([0.0, SM])
            .width(Length::Fill)
            .height(ROW_HEIGHT)
            .align_y(alignment::Vertical::Center)
            .style(filled(background)),
    )
    .on_press(Message::DockerSelected(resource.reference.clone()))
    .into()
}

fn table<'a>(pane: &DockerPane, list: &ResourceList, filter: &str, palette: &Palette) -> Element<'a, Message> {
    let shown = pane.shown(list, filter);
    let body: Element<Message> = if shown.is_empty() {
        container(label(i18n::text("gui.containers.nothing"), palette.fg_dim)).padding(MD).into()
    } else {
        column(shown.into_iter().map(|resource| {
            let selected = pane.selected.as_ref() == Some(&resource.reference);
            resource_row(list.kind, resource, selected, palette)
        }))
        .width(Length::Fill)
        .into()
    };
    column![
        container(line(headings(list.kind), palette.fg_dim, false, palette)).padding([0.0, MD + SM]),
        scrollable(container(body).padding([0.0, MD]).width(Length::Fill))
            .style(super::scroll::style(palette))
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn detail<'a>(pane: &DockerPane, kind: ResourceKind, palette: &Palette) -> Option<Element<'a, Message>> {
    let selected = pane.selected_resource()?;
    let mut buttons = row![].spacing(SM);
    for verb in verbs(kind) {
        let reason = pane.blocked(*verb);
        let press = reason.is_none().then_some(Message::DockerActionRequested(*verb));
        let button = text_button(&verb_text(*verb), press, Look::Normal, palette);
        buttons = buttons.push(match reason {
            Some(reason) => hinted(button, reason, iced::widget::tooltip::Position::Top, palette),
            None => button,
        });
    }
    let title =
        column![container(bold_label(fit(&selected.name, CELL_CELLS), palette.fg_bright)).clip(true)].spacing(SM);
    let title = if kind == ResourceKind::Projects {
        title.push(text_button(&tr("Logs"), Some(Message::DockerLogsRequested), Look::Normal, palette))
    } else {
        title
    };
    let title = title.push(buttons.wrap());
    let empty = Vec::new();
    let details = match (kind, pane.details()) {
        (ResourceKind::Projects, _) => Some(Ok(&empty)),
        (_, details) => details.map(Result::as_ref),
    };
    let body: Element<Message> = match details {
        None => wrapped_label(i18n::text("gui.containers.reading_details"), palette.fg_dim).into(),
        Some(Err(reason)) => wrapped_label(reason.clone(), palette.err).into(),
        Some(Ok(details)) => column(detail_lines(selected, details).into_iter().map(|(name, value)| {
            row![
                container(label(name, palette.fg_dim)).width(LABEL_WIDTH),
                wrapped_label(printable(&value), palette.fg)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .font(MONO)
                    .width(Length::Fill),
            ]
            .spacing(SM)
            .into()
        }))
        .width(Length::Fill)
        .into(),
    };
    let shown = scrollable(container(body).padding([SM, MD]).width(Length::Fill))
        .style(super::scroll::style(palette))
        .width(Length::Fill)
        .height(Length::Fill);
    Some(
        column![container(title).padding([SM, MD]).width(Length::Fill), hairline_across(palette), shown]
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

pub fn body<'a>(app: &'a App, kind: ResourceKind, palette: &Palette) -> Element<'a, Message> {
    let state = app.containers();
    let pane = &state.docker;
    match pane.list() {
        None => centered(label(i18n::text("gui.docker.loading"), palette.fg_dim)),
        Some(Err(message)) => centered(
            column![
                wrapped_label(message.clone(), palette.fg_dim).align_x(Alignment::Center),
                text_button(&tr("Retry"), Some(Message::ContainersRefresh), Look::Primary, palette),
            ]
            .spacing(MD)
            .align_x(Alignment::Center),
        ),
        Some(Ok(list)) => {
            let mut split =
                row![container(table(pane, list, &state.filter, palette)).width(TABLE_SHARE)].height(Length::Fill);
            if let Some(detail) = detail(pane, kind, palette) {
                split = split.push(hairline_down(palette)).push(container(detail).width(DETAIL_SHARE));
            }
            let mut page = column![toolbar(kind, palette)];
            if list.privilege == Privilege::Sudo {
                let note = wrapped_label(i18n::text("gui.containers.sudo_in_use"), palette.fg_dim);
                page = page.push(container(note).padding([SM, MD]));
            }
            page.push(split).width(Length::Fill).height(Length::Fill).into()
        }
    }
}

#[cfg(test)]
mod tests;

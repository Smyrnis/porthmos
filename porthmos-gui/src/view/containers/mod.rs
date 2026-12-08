use iced::widget::{column, container, mouse_area, row, scrollable, text_input};
use iced::{Alignment, Color, Element, Font, Length, alignment};
use porthmos_core::edit::printable;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    Container, ContainerFilter, ContainerVerb, ContainersSnapshot, ContainersState as ContainersEvent, Privilege,
    ResourceKind,
};

use super::button::{Look, hinted, hinted_if, text_button};
use super::services::{picker, shows_session_picker};
use super::spacing::{MD, SM};
use super::text_fit::{fit, full_text_hint};
use super::{bold_label, filled, hairline_across, hairline_down, label, wrapped_label};
use crate::app::{App, Message};
use crate::containers_view::{
    ContainersState, IMAGE_CELLS, NAME_CELLS, action_blocked, detail_lines, detail_placeholder, logs_blocked,
    row_cells, row_color, shell_blocked, shown_containers, stat_cells, stat_lines, stat_of,
};
use crate::geometry::ROW_HEIGHT;
use crate::theme::Palette;

const STATE_WIDTH: f32 = 96.0;
const CPU_WIDTH: f32 = 64.0;
const MEMORY_WIDTH: f32 = 80.0;
const WIDE: Length = Length::FillPortion(3);
const TABLE_SHARE: Length = Length::FillPortion(3);
const DETAIL_SHARE: Length = Length::FillPortion(2);
const LABEL_WIDTH: f32 = 168.0;
const QUESTION_NAME_CELLS: usize = 40;

const ALL_VERBS: [ContainerVerb; 4] =
    [ContainerVerb::Start, ContainerVerb::Stop, ContainerVerb::Restart, ContainerVerb::Remove];

pub fn title(verb: ContainerVerb) -> String {
    match verb {
        ContainerVerb::Start => tr("Start container"),
        ContainerVerb::Stop => tr("Stop container"),
        ContainerVerb::Restart => tr("Restart container"),
        ContainerVerb::Remove => tr("Remove container"),
    }
}

pub fn accept(verb: ContainerVerb) -> String {
    match verb {
        ContainerVerb::Start => tr("Start"),
        ContainerVerb::Stop => tr("Stop"),
        ContainerVerb::Restart => tr("Restart"),
        ContainerVerb::Remove => tr("Remove"),
    }
}

pub fn question(verb: ContainerVerb, name: &str) -> String {
    let key = match verb {
        ContainerVerb::Start => "gui.containers.start_question",
        ContainerVerb::Stop => "gui.containers.stop_question",
        ContainerVerb::Restart => "gui.containers.restart_question",
        ContainerVerb::Remove => "gui.containers.remove_question",
    };
    i18n::text_with(key, &[("name", &fit(&printable(name), QUESTION_NAME_CELLS))])
}

pub fn sudo_note(privilege: Privilege) -> Option<String> {
    (privilege == Privilege::Sudo).then(|| i18n::text("gui.containers.runs_with_sudo"))
}

pub fn sudo_line(app: &App) -> Option<String> {
    let privilege = app.containers().snapshot()?.privilege;
    (privilege == Privilege::Sudo).then(|| i18n::text("gui.containers.sudo_in_use"))
}

pub fn question_body<'a>(
    name: &str, verb: ContainerVerb, privilege: Privilege, palette: &Palette,
) -> Element<'a, Message> {
    let mut content = column![wrapped_label(question(verb, name), palette.fg)].spacing(SM);
    if let Some(note) = sudo_note(privilege) {
        content = content.push(wrapped_label(note, palette.fg_dim));
    }
    content.into()
}

fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

fn cell<'a>(text: String, width: impl Into<Length>, color: Color) -> Element<'a, Message> {
    let text = label(text, color).wrapping(iced::widget::text::Wrapping::None);
    container(text).width(width).clip(true).into()
}

fn head<'a>(palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    container(
        row![
            cell(tr("Name"), WIDE, dim),
            cell(tr("Image"), WIDE, dim),
            cell(tr("State"), STATE_WIDTH, dim),
            cell(tr("CPU"), CPU_WIDTH, dim),
            cell(tr("Memory"), MEMORY_WIDTH, dim),
            cell(i18n::text("gui.containers.column_status"), WIDE, dim),
            cell(tr("Ports"), WIDE, dim),
        ]
        .spacing(SM),
    )
    .padding([0.0, MD + SM])
    .width(Length::Fill)
    .into()
}

fn container_row<'a>(
    state_of: &ContainersState, entry: &Container, selected: bool, palette: &Palette,
) -> Element<'a, Message> {
    let dimmed = state_of.failing();
    let [cpu, memory] = stat_cells(state_of, entry);
    let color = row_color(entry, selected, dimmed, palette);
    let background = if selected { palette.row_focus } else { palette.bg };
    let [name, image, state, status, ports] = row_cells(entry);
    let top = iced::widget::tooltip::Position::Top;
    let line = row![
        hinted_if(cell(name, WIDE, color), full_text_hint(&entry.name, NAME_CELLS), top, palette),
        hinted_if(cell(image, WIDE, color), full_text_hint(&entry.image, IMAGE_CELLS), top, palette),
        cell(state, STATE_WIDTH, color),
        cell(cpu, CPU_WIDTH, color),
        cell(memory, MEMORY_WIDTH, color),
        cell(status, WIDE, color),
        cell(ports, WIDE, color),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    mouse_area(
        container(line)
            .padding([0.0, SM])
            .width(Length::Fill)
            .height(ROW_HEIGHT)
            .align_y(alignment::Vertical::Center)
            .style(filled(background)),
    )
    .on_press(Message::ContainerSelected(entry.id.clone()))
    .into()
}

fn table<'a>(state: &ContainersState, snapshot: &ContainersSnapshot, palette: &Palette) -> Element<'a, Message> {
    let shown = shown_containers(state, snapshot);
    let body: Element<Message> = if shown.is_empty() {
        container(label(i18n::text("gui.containers.nothing"), palette.fg_dim)).padding(MD).into()
    } else {
        column(shown.into_iter().map(|entry| {
            let selected = state.selected.as_ref() == Some(&entry.id);
            container_row(state, entry, selected, palette)
        }))
        .width(Length::Fill)
        .into()
    };
    column![
        head(palette),
        scrollable(container(body).padding([0.0, MD]).width(Length::Fill))
            .style(super::scroll::style(palette))
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn with_reason<'a>(button: Element<'a, Message>, reason: Option<String>, palette: &Palette) -> Element<'a, Message> {
    match reason {
        Some(reason) => hinted(button, reason, iced::widget::tooltip::Position::Top, palette),
        None => button,
    }
}

fn verb_button<'a>(state: &ContainersState, verb: ContainerVerb, palette: &Palette) -> Element<'a, Message> {
    let reason = action_blocked(state, verb);
    let press = reason.is_none().then_some(Message::ContainerActionRequested(verb));
    with_reason(text_button(&accept(verb), press, Look::Normal, palette), reason, palette)
}

fn open_button<'a>(title: String, message: Message, reason: Option<String>, palette: &Palette) -> Element<'a, Message> {
    let press = reason.is_none().then_some(message);
    with_reason(text_button(&title, press, Look::Normal, palette), reason, palette)
}

fn detail_body<'a>(state: &ContainersState, palette: &Palette) -> Element<'a, Message> {
    match state.shown_details() {
        None => wrapped_label(detail_placeholder(state), palette.fg_dim).into(),
        Some(Err(reason)) => wrapped_label(reason.clone(), palette.err).into(),
        Some(Ok(details)) => {
            let live = state.selected_container().and_then(|selected| stat_of(state, selected));
            let lines = live.into_iter().flat_map(stat_lines).chain(detail_lines(details));
            column(lines.map(|(name, value)| {
                row![
                    cell(name, LABEL_WIDTH, palette.fg_dim),
                    wrapped_label(printable(&value), palette.fg)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                        .font(Font::MONOSPACE)
                        .width(Length::Fill),
                ]
                .spacing(SM)
                .into()
            }))
            .width(Length::Fill)
            .into()
        }
    }
}

fn detail<'a>(state: &ContainersState, palette: &Palette) -> Option<Element<'a, Message>> {
    let selected = state.selected_container()?;
    let mut buttons = row![
        open_button(tr("Logs"), Message::ContainerLogsRequested, logs_blocked(state), palette),
        open_button(tr("Shell"), Message::ContainerShellRequested, shell_blocked(state), palette),
        open_button(tr("Files"), Message::ContainerFilesRequested, shell_blocked(state), palette),
    ]
    .spacing(SM);
    for verb in ALL_VERBS {
        buttons = buttons.push(verb_button(state, verb, palette));
    }
    let title =
        column![container(bold_label(fit(&selected.name, NAME_CELLS), palette.fg_bright)).clip(true), buttons.wrap(),]
            .spacing(SM);
    let shown = scrollable(container(detail_body(state, palette)).padding([SM, MD]).width(Length::Fill))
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

fn retry<'a>(palette: &Palette) -> Element<'a, Message> {
    text_button(&tr("Retry"), Some(Message::ContainersRefresh), Look::Primary, palette)
}

fn failing_bar<'a>(message: String, palette: &Palette) -> Element<'a, Message> {
    let notice = hinted(
        label(i18n::text("gui.containers.updating_failed"), palette.err).into(),
        message,
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let line = row![notice, retry(palette)].spacing(SM).align_y(Alignment::Center);
    container(line).padding([SM, MD]).width(Length::Fill).into()
}

fn snapshot_page<'a>(
    state: &ContainersState, snapshot: &ContainersSnapshot, failure: Option<String>, palette: &Palette,
) -> Element<'a, Message> {
    let mut page = column![];
    if let Some(message) = failure {
        page = page.push(failing_bar(message, palette));
    }
    let mut split = row![container(table(state, snapshot, palette)).width(TABLE_SHARE)].height(Length::Fill);
    if let Some(detail) = detail(state, palette) {
        split = split.push(hairline_down(palette)).push(container(detail).width(DETAIL_SHARE));
    }
    page = page.push(split);
    page.width(Length::Fill).height(Length::Fill).into()
}

fn body<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.containers();
    if let Some(kind) = state.docker.kind {
        return super::docker::body(app, kind, palette);
    }
    match &state.state {
        None => centered(label(i18n::text("gui.containers.loading"), palette.fg_dim)),
        Some(ContainersEvent::Unavailable(message)) => {
            centered(wrapped_label(message.to_string(), palette.fg_dim).align_x(Alignment::Center))
        }
        Some(ContainersEvent::Snapshot(snapshot)) => snapshot_page(state, snapshot, None, palette),
        Some(ContainersEvent::Failing(message)) => match state.snapshot() {
            Some(snapshot) => snapshot_page(state, snapshot, Some(message.to_string()), palette),
            None => centered(
                column![label(message.to_string(), palette.err), retry(palette)].spacing(MD).align_x(Alignment::Center),
            ),
        },
    }
}

fn filter_choice<'a>(
    key: &str, filter: ContainerFilter, current: ContainerFilter, palette: &Palette,
) -> Element<'a, Message> {
    let look = if filter == current { Look::Chosen } else { Look::Normal };
    let title = i18n::text(&format!("gui.containers.filter_{key}"));
    text_button(&title, Some(Message::ContainersStatusFilterChanged(filter)), look, palette)
}

fn view_choice<'a>(
    title: String, kind: Option<ResourceKind>, current: Option<ResourceKind>, palette: &Palette,
) -> Element<'a, Message> {
    let look = if kind == current { Look::Chosen } else { Look::Normal };
    text_button(&title, Some(Message::DockerViewChosen(kind)), look, palette)
}

fn views<'a>(current: Option<ResourceKind>, palette: &Palette) -> Element<'a, Message> {
    row![
        view_choice(tr("Containers"), None, current, palette),
        view_choice(tr("Images"), Some(ResourceKind::Images), current, palette),
        view_choice(tr("Volumes"), Some(ResourceKind::Volumes), current, palette),
        view_choice(tr("Networks"), Some(ResourceKind::Networks), current, palette),
        view_choice(tr("Compose"), Some(ResourceKind::Projects), current, palette),
    ]
    .spacing(SM)
    .wrap()
    .into()
}

fn header<'a>(app: &App, palette: &Palette) -> Element<'a, Message> {
    let state = app.containers();
    let mut line = row![].spacing(SM).align_y(Alignment::Center);
    if shows_session_picker(app) {
        line = line.push(picker(app, palette));
    }
    let containers = state.docker.kind.is_none();
    if containers {
        line = line
            .push(filter_choice("all", ContainerFilter::All, state.status, palette))
            .push(filter_choice("running", ContainerFilter::Running, state.status, palette))
            .push(filter_choice("stopped", ContainerFilter::Stopped, state.status, palette));
    }
    let placeholder = if containers { tr("Filter containers") } else { tr("Filter by name") };
    line = line.push(
        text_input(&placeholder, &state.filter)
            .style(super::input::style(palette))
            .on_input(Message::ContainersFilterChanged)
            .size(13.0)
            .font(Font::DEFAULT)
            .width(Length::Fill),
    );
    let refresh = text_button(&tr("Refresh"), state.started.map(|_| Message::ContainersRefresh), Look::Normal, palette);
    let mut page = column![views(state.docker.kind, palette), line.push(refresh)].spacing(SM);
    if containers && let Some(note) = sudo_line(app) {
        page = page.push(wrapped_label(note, palette.fg_dim));
    }
    container(page).padding([SM, MD]).width(Length::Fill).into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    if app.health_target().is_none() {
        return centered(label(tr("Connect to a server first"), palette.fg_dim));
    }
    column![
        header(app, palette),
        hairline_across(palette),
        container(body(app, palette)).width(Length::Fill).height(Length::Fill),
    ]
    .into()
}

#[cfg(test)]
mod tests;

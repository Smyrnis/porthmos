use iced::widget::{column, container, mouse_area, pick_list, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    InitSystem, ServiceVerb, ServicesSnapshot, ServicesState as ServicesEvent, SessionId, StatusFilter, Unit, UnitName,
};
use porthmos_ui::state::{self, Action as StateAction, Kind as StateKind, State};
use porthmos_ui::{SANS, code_mono};

use super::button::{Look, hinted, hinted_if, text_button};
use super::server_header::{card_face, link, segmented};
use super::spacing::{LG, MD, SM};
use super::text_fit::{fit, full_text_hint};
use super::{bold_label, hairline_down, label, wrapped_label};
use crate::app::{App, Message};
use crate::services_view::{
    Group, ServicesState, active_text, boot_text, counts, grouped, init_script, shown_units, state_color, state_text,
    status_blocked, verb_blocked,
};
use crate::shortcuts::Action;
use crate::theme::Palette;
use porthmos_ui::table::{column_header, table_row};

const PICKER_WIDTH: f32 = 220.0;
const STATE_WIDTH: f32 = 112.0;
const NAME_WIDTH: f32 = 240.0;
const BOOT_WIDTH: f32 = 104.0;
const NAME_CELLS: usize = 30;
const DESCRIPTION_CELLS: usize = 200;
const DETAIL_WIDTH: f32 = 380.0;
const SERVICE_ROW_HEIGHT: f32 = 30.0;
const GROUP_HEIGHT: f32 = 28.0;
const LABEL_WIDTH: f32 = 96.0;
const STATUS_LINES: f32 = 8.0;
const STATUS_BOX_HEIGHT: f32 = STATUS_LINES * 20.0;

pub fn shows_session_picker(app: &App) -> bool {
    app.health_session_names().len() >= 2
}

fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

fn cell<'a>(text: String, width: f32, color: Color) -> Element<'a, Message> {
    container(label(text, color)).width(width).clip(true).into()
}

fn wide_cell<'a>(text: String, color: Color) -> Element<'a, Message> {
    container(label(text, color)).width(Length::Fill).clip(true).into()
}

fn head<'a>(palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    column_header(
        row![
            cell(tr("State"), STATE_WIDTH, dim),
            cell(tr("Name"), NAME_WIDTH, dim),
            cell(tr("At boot"), BOOT_WIDTH, dim),
            wide_cell(tr("Description"), dim),
        ]
        .spacing(SM),
        palette,
    )
}

pub fn name_tooltip(name: &str) -> Option<String> {
    full_text_hint(name, NAME_CELLS)
}

fn nothing<'a>(palette: &Palette) -> Element<'a, Message> {
    container(label(i18n::text("gui.services.nothing"), palette.fg_dim)).padding(MD).into()
}

fn name_cell<'a>(name: &str, color: Color, palette: &Palette) -> Element<'a, Message> {
    let shown: Element<Message> =
        container(bold_label(fit(name, NAME_CELLS), color)).width(NAME_WIDTH).clip(true).into();
    hinted_if(shown, name_tooltip(name), iced::widget::tooltip::Position::Top, palette)
}

fn unit_row<'a>(unit: &Unit, selected: bool, dimmed: bool, palette: &Palette) -> Element<'a, Message> {
    let dim = |color: Color| if dimmed { palette.fg_dim } else { color };
    let text_color = if selected && !dimmed { palette.fg_focus } else { dim(palette.fg) };
    let line = row![
        cell(state_text(unit), STATE_WIDTH, dim(state_color(unit, palette))),
        name_cell(&unit.name, if selected && !dimmed { palette.fg_focus } else { dim(palette.fg_bright) }, palette),
        cell(boot_text(unit.boot), BOOT_WIDTH, text_color),
        wide_cell(
            fit(&unit.description, DESCRIPTION_CELLS),
            if selected && !dimmed { palette.fg_focus } else { dim(palette.fg_muted) }
        ),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    mouse_area(table_row(line, selected, palette).height(SERVICE_ROW_HEIGHT))
        .on_press(Message::ServiceSelected(unit.name.clone()))
        .into()
}

fn group_title(group: Group) -> String {
    let key = match group {
        Group::Failed => "gui.services.group_failed",
        Group::Running => "gui.services.group_running",
        Group::StoppedAtBoot => "gui.services.group_stopped_boot",
        Group::StoppedOffBoot => "gui.services.group_stopped_off",
    };
    i18n::text(key)
}

fn group_row<'a>(group: Group, palette: &Palette) -> Element<'a, Message> {
    container(label(group_title(group), palette.fg_dim))
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(GROUP_HEIGHT)
        .align_y(iced::alignment::Vertical::Bottom)
        .into()
}

fn table<'a>(
    state: &ServicesState, snapshot: &ServicesSnapshot, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let units = shown_units(state, snapshot);
    let body: Element<Message> = if units.is_empty() {
        nothing(palette)
    } else {
        let mut rows = column![].width(Length::Fill);
        for (group, members) in grouped(units) {
            rows = rows.push(group_row(group, palette));
            for unit in members {
                let selected = state.selected.as_deref() == Some(unit.name.as_str());
                rows = rows.push(unit_row(unit, selected, dimmed, palette));
            }
        }
        rows.into()
    };
    column![
        head(palette),
        scrollable(container(body).padding([0.0, MD]).width(Length::Fill))
            .style(super::scroll::style(palette))
            .width(Length::Fill)
            .height(Length::Fill),
        container(label(i18n::text("gui.services.keys_hint"), palette.fg_dim)).padding([SM, LG]),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn verb_title(verb: ServiceVerb) -> String {
    match verb {
        ServiceVerb::Start => tr("Start"),
        ServiceVerb::Stop => tr("Stop\u{2026}"),
        ServiceVerb::Restart => tr("Restart"),
        ServiceVerb::Reload => tr("Reload"),
        ServiceVerb::Enable => tr("Enable at boot"),
        ServiceVerb::Disable => tr("Disable at boot"),
    }
}

pub fn verb_press(
    state: &ServicesState, snapshot: &ServicesSnapshot, verb: ServiceVerb,
) -> (Option<Message>, Option<String>) {
    let reason = verb_blocked(state, snapshot, verb);
    (reason.is_none().then_some(Message::ServiceActionRequested(verb)), reason)
}

pub fn status_press(state: &ServicesState, snapshot: &ServicesSnapshot) -> (Option<Message>, Option<String>) {
    let reason = status_blocked(state, snapshot);
    (reason.is_none().then_some(Message::ServiceStatusRequested), reason)
}

pub fn logs_press(state: &ServicesState, init: InitSystem) -> (Option<Message>, Option<String>) {
    match state.selected.as_deref() {
        None => (None, Some(i18n::text("gui.services.select_first"))),
        Some(name) if UnitName::for_init(init, name).is_none() => (None, Some(i18n::text("gui.services.unsafe_name"))),
        Some(_) if init != InitSystem::Systemd => (None, Some(i18n::text("gui.services.no_journal"))),
        Some(_) => (Some(Message::ServiceLogsRequested), None),
    }
}

fn verb_button<'a>(
    state: &ServicesState, snapshot: &ServicesSnapshot, verb: ServiceVerb, look: Look, palette: &Palette,
) -> Element<'a, Message> {
    let (press, reason) = verb_press(state, snapshot, verb);
    with_reason(text_button(&verb_title(verb), press, look, palette), reason, palette)
}

fn with_reason<'a>(button: Element<'a, Message>, reason: Option<String>, palette: &Palette) -> Element<'a, Message> {
    match reason {
        Some(reason) => hinted(button, reason, iced::widget::tooltip::Position::Top, palette),
        None => button,
    }
}

fn status_box<'a>(state: &ServicesState, palette: &Palette) -> Option<Element<'a, Message>> {
    let (unit, content) = state.status_text.as_ref()?;
    (state.selected.as_ref() == Some(unit)).then(|| {
        let shown =
            text(content.clone()).size(porthmos_ui::text::BODY).font(code_mono()).color(palette.fg).width(Length::Fill);
        let face = card_face(palette);
        container(
            scrollable(container(shown).padding(SM).width(Length::Fill))
                .style(super::scroll::style(palette))
                .width(Length::Fill)
                .height(STATUS_BOX_HEIGHT),
        )
        .style(move |_| face)
        .into()
    })
}

fn key_value<'a>(name: String, value: String, palette: &Palette) -> Element<'a, Message> {
    row![container(label(name, palette.fg_dim)).width(LABEL_WIDTH), label(value, palette.fg)]
        .spacing(SM)
        .align_y(Alignment::Center)
        .into()
}

fn detail<'a>(state: &ServicesState, snapshot: &ServicesSnapshot, palette: &Palette) -> Option<Element<'a, Message>> {
    let selected = state.selected.as_deref()?;
    let unit = snapshot.units.iter().find(|unit| unit.name == selected)?;
    let title = row![
        bold_label(fit(&unit.name, NAME_CELLS), palette.fg_bright),
        label(state_text(unit), state_color(unit, palette)),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    let about = match init_script(snapshot.init, &unit.name) {
        Some(path) if !unit.description.is_empty() => format!("{} \u{b7} {path}", unit.description),
        Some(path) => path,
        None => unit.description.clone(),
    };
    let first = row![
        verb_button(state, snapshot, ServiceVerb::Restart, Look::Primary, palette),
        verb_button(state, snapshot, ServiceVerb::Reload, Look::Normal, palette),
        verb_button(state, snapshot, ServiceVerb::Stop, Look::Normal, palette),
        verb_button(state, snapshot, ServiceVerb::Start, Look::Normal, palette),
    ]
    .spacing(SM);
    let boot_verb =
        if unit.boot == Some(porthmos_core::BootState::Enabled) { ServiceVerb::Disable } else { ServiceVerb::Enable };
    let second = row![
        verb_button(state, snapshot, boot_verb, Look::Normal, palette),
        text_button(
            &tr("Ask the agent"),
            Some(Message::ActionRequested(Action::AskAgentAboutService)),
            Look::Normal,
            palette
        ),
    ]
    .spacing(SM);
    let (status, status_reason) = status_press(state, snapshot);
    let (logs, logs_reason) = logs_press(state, snapshot.init);
    let links = row![
        with_reason(link_or_dim(tr("Show status"), status, palette), status_reason, palette),
        space().width(Length::Fill),
        with_reason(link_or_dim(tr("Open logs"), logs, palette), logs_reason, palette),
    ]
    .align_y(Alignment::Center);
    let mut page = column![
        title,
        wrapped_label(about, palette.fg_muted),
        key_value(tr("At boot"), boot_text(unit.boot), palette),
        key_value(tr("State"), state_detail(unit), palette),
        label(tr("Actions"), palette.fg_dim),
        first,
        second,
        links,
    ]
    .spacing(SM);
    if let Some(output) = status_box(state, palette) {
        page = page.push(output);
    }
    Some(
        container(scrollable(container(page).padding(LG)).style(super::scroll::style(palette)))
            .width(DETAIL_WIDTH)
            .height(Length::Fill)
            .into(),
    )
}

fn state_detail(unit: &Unit) -> String {
    active_text(unit.active)
}

fn link_or_dim<'a>(title: String, press: Option<Message>, palette: &Palette) -> Element<'a, Message> {
    match press {
        Some(press) => link(title, press, palette),
        None => label(title, palette.fg_dim).into(),
    }
}

fn failing_bar<'a>(message: String, palette: &Palette) -> Element<'a, Message> {
    let notice = hinted(
        label(i18n::text("gui.services.updating_failed"), palette.err).into(),
        message,
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let line = row![notice, text_button(&tr("Retry"), Some(Message::ServicesRetry), Look::Primary, palette)]
        .spacing(SM)
        .align_y(Alignment::Center);
    container(line).padding([SM, MD]).width(Length::Fill).into()
}

fn snapshot_page<'a>(
    state: &ServicesState, snapshot: &ServicesSnapshot, failure: Option<String>, palette: &Palette,
) -> Element<'a, Message> {
    let mut main = column![];
    if let Some(message) = failure {
        main = main.push(failing_bar(message, palette));
    }
    main = main.push(filters(state, snapshot, palette));
    main = main.push(table(state, snapshot, state.failing(), palette));
    let mut page = row![container(main).width(Length::Fill).height(Length::Fill)];
    if let Some(detail) = detail(state, snapshot, palette) {
        page = page.push(hairline_down(palette)).push(detail);
    }
    page.width(Length::Fill).height(Length::Fill).into()
}

fn body<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.services();
    match &state.state {
        None => centered(label(i18n::text("gui.services.loading"), palette.fg_dim)),
        Some(ServicesEvent::Unavailable(message)) => {
            state::page(State::new(StateKind::Info, message.to_string()), palette)
        }
        Some(ServicesEvent::Snapshot(snapshot)) => snapshot_page(state, snapshot, None, palette),
        Some(ServicesEvent::Failing(message)) => match state.snapshot() {
            Some(snapshot) => snapshot_page(state, snapshot, Some(message.to_string()), palette),
            None => {
                let retry = StateAction::primary(tr("Retry"), Some(Message::ServicesRetry));
                state::page(State::new(StateKind::Error, message.to_string()).primary(retry), palette)
            }
        },
    }
}

fn status_choices(state: &ServicesState, snapshot: &ServicesSnapshot, palette: &Palette) -> Element<'static, Message> {
    let counts = counts(snapshot);
    let count = |key: &str, number: usize| i18n::text_with(key, &[("count", &number.to_string())]);
    let choice = |title: String, status: StatusFilter| {
        (title, Message::ServicesStatusFilterChanged(status), status == state.status)
    };
    segmented(
        vec![
            choice(count("gui.services.count_all", counts.all), StatusFilter::All),
            choice(count("gui.services.count_running", counts.running), StatusFilter::Running),
            choice(count("gui.services.count_stopped", counts.stopped), StatusFilter::Stopped),
            choice(count("gui.services.count_failed", counts.failed), StatusFilter::Failed),
        ],
        palette,
    )
}

fn filters<'a>(state: &ServicesState, snapshot: &ServicesSnapshot, palette: &Palette) -> Element<'a, Message> {
    let line = row![
        status_choices(state, snapshot, palette),
        text_input(&tr("Filter services"), &state.filter)
            .style(super::input::style(palette))
            .on_input(Message::ServicesFilterChanged)
            .size(porthmos_ui::text::BODY)
            .font(SANS)
            .width(Length::Fill),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    container(line).padding([SM, MD]).width(Length::Fill).into()
}

pub(super) fn picker<'a>(app: &App, palette: &Palette) -> Element<'a, Message> {
    session_picker(app, app.health_target(), Message::HealthSessionChosen, palette)
}

pub(super) fn session_picker<'a>(
    app: &App, shown: Option<SessionId>, chosen: fn(String) -> Message, palette: &Palette,
) -> Element<'a, Message> {
    let current = shown.and_then(|id| app.sessions().by_id(id)).map(|session| session.name.clone());
    pick_list(app.health_session_names(), current, chosen)
        .text_size(13.0)
        .padding([SM, SM])
        .style(super::dropdown::style(palette))
        .menu_style(super::dropdown::menu_style(palette))
        .width(Length::Fixed(PICKER_WIDTH))
        .into()
}

pub fn controls(app: &App) -> Vec<Element<'_, Message>> {
    let palette = app.palette();
    if app.health_target().is_none() {
        return Vec::new();
    }
    let mut controls = Vec::new();
    if shows_session_picker(app) {
        controls.push(picker(app, palette));
    }
    let refresh = app.services().started.map(|_| Message::ServicesRefresh);
    controls.push(text_button(&tr("Refresh"), refresh, Look::Normal, palette));
    controls
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    if app.health_target().is_none() {
        return centered(label(tr("Connect to a server first"), palette.fg_dim));
    }
    container(body(app, palette)).width(Length::Fill).height(Length::Fill).into()
}

#[cfg(test)]
mod tests;

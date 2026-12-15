use iced::widget::{button, column, container, mouse_area, pick_list, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    CheckKind, NetInterface, PortsSnapshot, PortsState as PortsEvent, Socket, arranged_sockets, size_text,
};
use porthmos_ui::{SANS, code_mono};

use super::button::{Look, hinted, hinted_if, text_button};
use super::server_header::card;
use super::spacing::{LG, MD, SM, XS};
use super::text_fit::{fit, full_text_hint};
use super::{bold_label, filled, hairline_across, label, wrapped_label};
use crate::app::{App, Message};
use crate::ports_view::{
    CheckForm, PortsPane, PortsState, addresses_text, interface_state_text, listening_groups, mac_text, mtu_text,
    outcome_text, owner_hint, owner_text, port_of, protocol_text, socket_key, socket_state_text, succeeded,
    tunnelled_to, usually_text,
};
use crate::theme::Palette;
use porthmos_ui::table::{column_header, table_row};

const PICKER_WIDTH: f32 = 220.0;
const LISTEN_ROW_HEIGHT: f32 = 30.0;
const GROUP_HEIGHT: f32 = 32.0;
const NUMBER_WIDTH: f32 = 88.0;
const ADDRESS_SHORT_WIDTH: f32 = 176.0;
const USUALLY_WIDTH: f32 = 160.0;
const ACTION_WIDTH: f32 = 248.0;
const FILTER_WIDTH: f32 = 320.0;
const UNDERLINE: f32 = 2.0;
const HOST_WIDTH: f32 = 280.0;
const PORT_WIDTH: f32 = 96.0;
const PROTOCOL_WIDTH: f32 = 64.0;
const ADDRESS_WIDTH: f32 = 224.0;
const STATE_WIDTH: f32 = 112.0;
const NAME_WIDTH: f32 = 112.0;
const LINK_WIDTH: f32 = 72.0;
const MAC_WIDTH: f32 = 152.0;
const MTU_WIDTH: f32 = 64.0;
const TRAFFIC_WIDTH: f32 = 96.0;
const ADDRESS_CELLS: usize = 28;
const NAME_CELLS: usize = 14;
const OWNER_CELLS: usize = 80;
const ADDRESSES_CELLS: usize = 120;

pub fn shows_session_picker(app: &App) -> bool {
    app.health_session_names().len() >= 2
}

pub fn shows_filter(pane: PortsPane) -> bool {
    matches!(pane, PortsPane::Listening | PortsPane::Connections)
}

pub fn hidden_owner_banner(app: &App, snapshot: &PortsSnapshot) -> Option<String> {
    let hidden = snapshot.listening.iter().chain(&snapshot.connections).any(|socket| socket.owner.is_none());
    if !hidden {
        return None;
    }
    let user = app
        .health_target()
        .and_then(|id| app.sessions().by_id(id))
        .and_then(|session| app.manager().entries().iter().find(|entry| entry.name == session.name))
        .map(|entry| entry.username.clone())
        .filter(|name| !name.is_empty());
    Some(match user {
        Some(user) => i18n::text_with("gui.ports.hidden_banner", &[("user", &user)]),
        None => i18n::text("gui.ports.hidden_banner_anon"),
    })
}

pub fn shown_listening<'a>(state: &PortsState, snapshot: &'a PortsSnapshot) -> Vec<&'a Socket> {
    arranged_sockets(&snapshot.listening, &state.filter)
}

pub fn shown_connections<'a>(state: &PortsState, snapshot: &'a PortsSnapshot) -> Vec<&'a Socket> {
    arranged_sockets(&snapshot.connections, &state.filter)
}

pub fn row_color(dimmed: bool, palette: &Palette) -> Color {
    if dimmed { palette.fg_dim } else { palette.fg }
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

fn cells(line: iced::widget::Row<'_, Message>) -> iced::widget::Row<'_, Message> {
    line.spacing(SM).align_y(Alignment::Center)
}

pub fn owner_tooltip(uid: u32, socket: &Socket) -> Option<String> {
    owner_hint(uid, socket).or_else(|| full_text_hint(&owner_text(socket), OWNER_CELLS))
}

pub fn address_tooltip(address: &str) -> Option<String> {
    full_text_hint(address, ADDRESS_CELLS)
}

fn address_cell<'a>(address: &str, color: Color, palette: &Palette) -> Element<'a, Message> {
    let cell = cell(fit(address, ADDRESS_CELLS), ADDRESS_WIDTH, color);
    hinted_if(cell, address_tooltip(address), iced::widget::tooltip::Position::Top, palette)
}

fn owner_cell<'a>(uid: u32, socket: &Socket, color: Color, palette: &Palette) -> Element<'a, Message> {
    let cell = wide_cell(fit(&owner_text(socket), OWNER_CELLS), color);
    hinted_if(cell, owner_tooltip(uid, socket), iced::widget::tooltip::Position::Top, palette)
}

fn socket_head<'a>(connections: bool, palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    let mut line = row![cell(tr("Protocol"), PROTOCOL_WIDTH, dim), cell(tr("Local address"), ADDRESS_WIDTH, dim)];
    if connections {
        line = line.push(cell(tr("Remote address"), ADDRESS_WIDTH, dim)).push(cell(tr("State"), STATE_WIDTH, dim));
    }
    column_header(cells(line.push(wide_cell(tr("Process"), dim))), palette)
}

fn socket_row<'a>(
    socket: &Socket, connections: bool, uid: u32, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let color = row_color(dimmed, palette);
    let mut line = row![
        cell(protocol_text(socket.protocol).to_string(), PROTOCOL_WIDTH, color),
        address_cell(&socket.local, color, palette),
    ];
    if connections {
        line = line.push(address_cell(&socket.remote, color, palette)).push(cell(
            socket_state_text(socket.state).to_string(),
            STATE_WIDTH,
            color,
        ));
    }
    table_row(cells(line.push(owner_cell(uid, socket, color, palette))), false, palette).into()
}

fn interface_head<'a>(palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    let titles = row![
        cell(tr("Name"), NAME_WIDTH, dim),
        cell(tr("State"), LINK_WIDTH, dim),
        wide_cell(tr("Addresses"), dim),
        cell(tr("MAC"), MAC_WIDTH, dim),
        cell(tr("MTU"), MTU_WIDTH, dim),
        cell(tr("Received"), TRAFFIC_WIDTH, dim),
        cell(tr("Sent"), TRAFFIC_WIDTH, dim),
    ];
    column_header(cells(titles), palette)
}

fn interface_row<'a>(interface: &NetInterface, dimmed: bool, palette: &Palette) -> Element<'a, Message> {
    let color = row_color(dimmed, palette);
    let line = row![
        hinted_if(
            cell(fit(&interface.name, NAME_CELLS), NAME_WIDTH, color),
            full_text_hint(&interface.name, NAME_CELLS),
            iced::widget::tooltip::Position::Top,
            palette,
        ),
        cell(interface_state_text(interface.up), LINK_WIDTH, color),
        wide_cell(fit(&addresses_text(interface), ADDRESSES_CELLS), color),
        cell(mac_text(interface), MAC_WIDTH, color),
        cell(mtu_text(interface), MTU_WIDTH, color),
        cell(size_text(interface.rx_bytes), TRAFFIC_WIDTH, color),
        cell(size_text(interface.tx_bytes), TRAFFIC_WIDTH, color),
    ];
    table_row(cells(line), false, palette).into()
}

fn nothing<'a>(palette: &Palette) -> Element<'a, Message> {
    container(label(i18n::text("gui.ports.nothing"), palette.fg_dim)).padding(MD).into()
}

fn table<'a>(head: Element<'a, Message>, rows: Vec<Element<'a, Message>>, palette: &Palette) -> Element<'a, Message> {
    let body: Element<Message> =
        if rows.is_empty() { nothing(palette) } else { column(rows).width(Length::Fill).into() };
    column![
        head,
        scrollable(container(body).padding([0.0, MD]).width(Length::Fill))
            .style(super::scroll::style(palette))
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .width(Length::Fill)
    .into()
}

fn mono<'a>(content: String, bold: bool, color: Color) -> iced::widget::Text<'a> {
    let mut font = code_mono();
    if bold {
        font.weight = iced::font::Weight::Bold;
    }
    text(content).size(porthmos_ui::text::BODY).font(font).color(color)
}

fn listening_head<'a>(palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    column_header(
        cells(row![
            cell(tr("Port"), NUMBER_WIDTH, dim),
            cell(tr("Protocol"), PROTOCOL_WIDTH, dim),
            cell(tr("Address"), ADDRESS_SHORT_WIDTH, dim),
            cell(tr("Usually"), USUALLY_WIDTH, dim),
            wide_cell(tr("Process"), dim),
        ]),
        palette,
    )
}

fn host_text(local: &str) -> String {
    crate::ports_view::host_of(local).to_string()
}

fn listening_row<'a>(
    app: &App, socket: &Socket, selected: bool, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let color = if selected && !dimmed { palette.fg_focus } else { row_color(dimmed, palette) };
    let port = port_of(&socket.local);
    let process_color = if socket.owner.is_none() { palette.fg_dim } else { color };
    let usually_color = if usually_text(socket) == "\u{2014}" { palette.fg_dim } else { color };
    let tail: Element<Message> = if selected && !dimmed {
        row![
            super::button::compact_button(&tr("Check"), Some(Message::PortCheckRequested), palette),
            super::button::compact_button(&tr("Tunnel here\u{2026}"), Some(Message::PortTunnelRequested), palette),
            super::button::compact_button(&tr("Copy"), Some(Message::PortCopyRequested), palette),
        ]
        .spacing(XS)
        .into()
    } else if let Some(local_port) = port.and_then(|port| tunnel_for(app, port)) {
        label(i18n::text_with("gui.ports.tunnelled", &[("port", &local_port.to_string())]), palette.ok).into()
    } else {
        space().into()
    };
    let line = cells(row![
        container(mono(port.map_or_else(|| "\u{2014}".to_string(), |port| port.to_string()), true, color))
            .width(NUMBER_WIDTH),
        cell(protocol_text(socket.protocol).to_string(), PROTOCOL_WIDTH, color),
        container(mono(host_text(&socket.local), false, color)).width(ADDRESS_SHORT_WIDTH),
        cell(usually_text(socket), USUALLY_WIDTH, usually_color),
        container(label(fit(&owner_text(socket), OWNER_CELLS), process_color)).width(Length::Fill).clip(true),
        container(tail).width(ACTION_WIDTH).align_x(iced::alignment::Horizontal::Right),
    ]);
    mouse_area(table_row(line, selected, palette).height(LISTEN_ROW_HEIGHT))
        .on_press(Message::PortSelected(socket_key(socket)))
        .into()
}

fn tunnel_for(app: &App, port: u16) -> Option<u16> {
    let connection = app.health_target().and_then(|id| app.sessions().by_id(id)).map(|session| session.name.clone())?;
    tunnelled_to(&app.features().summary(crate::features::TUNNELS).forwards, &connection, port)
}

fn group_row<'a>(title: String, note: String, palette: &Palette) -> Element<'a, Message> {
    container(
        row![bold_label(title, palette.fg_bright), label(note, palette.fg_dim)].spacing(SM).align_y(Alignment::Center),
    )
    .padding([0.0, SM])
    .width(Length::Fill)
    .height(GROUP_HEIGHT)
    .align_y(iced::alignment::Vertical::Bottom)
    .into()
}

fn listening_rows<'a>(
    app: &App, state: &PortsState, snapshot: &PortsSnapshot, dimmed: bool, palette: &Palette,
) -> Vec<Element<'a, Message>> {
    let (open, local) = listening_groups(shown_listening(state, snapshot));
    let mut rows = Vec::new();
    for (title, note, members) in [
        (i18n::text("gui.ports.group_open"), i18n::text("gui.ports.group_open_note"), open),
        (i18n::text("gui.ports.group_local"), i18n::text("gui.ports.group_local_note"), local),
    ] {
        if members.is_empty() {
            continue;
        }
        rows.push(group_row(title, note, palette));
        for socket in members {
            let selected = state.selected.as_deref() == Some(socket_key(socket).as_str());
            rows.push(listening_row(app, socket, selected, dimmed, palette));
        }
    }
    rows
}

fn tables<'a>(
    app: &App, state: &PortsState, snapshot: &PortsSnapshot, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let uid = snapshot.uid;
    match state.pane {
        PortsPane::Listening => {
            table(listening_head(palette), listening_rows(app, state, snapshot, dimmed, palette), palette)
        }
        PortsPane::Connections => {
            let rows = shown_connections(state, snapshot)
                .into_iter()
                .map(|socket| socket_row(socket, true, uid, dimmed, palette))
                .collect();
            table(socket_head(true, palette), rows, palette)
        }
        PortsPane::Checks => column![].into(),
        PortsPane::Interfaces => {
            let rows = snapshot.interfaces.iter().map(|interface| interface_row(interface, dimmed, palette)).collect();
            table(interface_head(palette), rows, palette)
        }
    }
}

fn failing_bar<'a>(message: String, palette: &Palette) -> Element<'a, Message> {
    let notice = hinted(
        label(i18n::text("gui.ports.updating_failed"), palette.err).into(),
        message,
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let line = row![notice, text_button(&tr("Retry"), Some(Message::PortsRetry), Look::Primary, palette)]
        .spacing(SM)
        .align_y(Alignment::Center);
    container(line).padding([SM, MD]).width(Length::Fill).into()
}

fn partial<'a>(snapshot: &PortsSnapshot, palette: &Palette) -> Option<Element<'a, Message>> {
    (!snapshot.problems.is_empty()).then(|| {
        container(label(i18n::text("gui.ports.partial"), palette.fg_dim)).padding([0.0, MD]).width(Length::Fill).into()
    })
}

fn banner<'a>(text: String, palette: &Palette) -> Element<'a, Message> {
    let line = row![label("\u{24d8}", palette.fg_dim), label(text, palette.fg)].spacing(SM).align_y(Alignment::Center);
    container(card(line, palette)).padding([SM, MD]).into()
}

fn snapshot_page<'a>(
    app: &App, state: &PortsState, snapshot: &PortsSnapshot, failure: Option<String>, palette: &Palette,
) -> Element<'a, Message> {
    let mut page = column![];
    if let Some(message) = failure {
        page = page.push(failing_bar(message, palette));
    }
    if let Some(partial) = partial(snapshot, palette) {
        page = page.push(partial);
    }
    if state.pane != PortsPane::Interfaces
        && let Some(text) = hidden_owner_banner(app, snapshot)
    {
        page = page.push(banner(text, palette));
    }
    page = page.push(container(tables(app, state, snapshot, state.failing(), palette)).height(Length::Fill));
    if state.pane == PortsPane::Listening {
        page = page.push(container(wrapped_label(i18n::text("gui.ports.footer"), palette.fg_dim)).padding([SM, LG]));
    }
    page.into()
}

fn kind_button<'a>(title: String, kind: CheckKind, current: CheckKind, palette: &Palette) -> Element<'a, Message> {
    let look = if kind == current { Look::Chosen } else { Look::Normal };
    text_button(&title, Some(Message::CheckKindChosen(kind)), look, palette)
}

fn check_input<'a>(
    placeholder: &str, value: &str, changed: fn(String) -> Message, width: f32, palette: &Palette,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .style(super::input::style(palette))
        .on_input(changed)
        .on_submit(Message::CheckRequested)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fixed(width))
        .into()
}

fn check_result<'a>(form: &CheckForm, palette: &Palette) -> Element<'a, Message> {
    if form.running {
        return label(i18n::text("gui.ports.check.running"), palette.fg_dim).into();
    }
    if let Some(problem) = form.problem() {
        return label(problem, palette.err).into();
    }
    let Some((check, outcome)) = &form.result else {
        return wrapped_label(i18n::text("gui.ports.check.hint"), palette.fg_dim).into();
    };
    let (glyph, color) = if succeeded(outcome) { ("\u{25cf}", palette.ok) } else { ("!", palette.err) };
    row![
        super::dot(glyph, color),
        label(check.target(), palette.fg_bright),
        container(wrapped_label(outcome_text(outcome), palette.fg)).width(Length::Fill),
    ]
    .spacing(SM)
    .into()
}

fn checks_page<'a>(form: &CheckForm, palette: &Palette) -> Element<'a, Message> {
    let kinds = row![
        kind_button(tr("Port"), CheckKind::Port, form.kind, palette),
        kind_button(tr("Ping"), CheckKind::Ping, form.kind, palette),
        kind_button(tr("Name lookup"), CheckKind::Lookup, form.kind, palette),
    ]
    .spacing(SM);
    let mut fields =
        row![check_input(&tr("Host name or address"), &form.host, Message::CheckHostChanged, HOST_WIDTH, palette)]
            .spacing(SM)
            .align_y(Alignment::Center);
    if form.kind == CheckKind::Port {
        fields = fields.push(check_input(&tr("Port"), &form.port, Message::CheckPortChanged, PORT_WIDTH, palette));
    }
    let run = form.ready().map(|_| Message::CheckRequested);
    fields = fields.push(text_button(&tr("Check"), run, Look::Primary, palette));
    container(column![kinds, fields, check_result(form, palette)].spacing(MD)).padding(MD).width(Length::Fill).into()
}

fn body<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.ports();
    if state.pane == PortsPane::Checks {
        return checks_page(&state.checks, palette);
    }
    match &state.state {
        None => centered(label(i18n::text("gui.ports.loading"), palette.fg_dim)),
        Some(PortsEvent::Unavailable(message)) => centered(label(message.to_string(), palette.fg_dim)),
        Some(PortsEvent::Snapshot(snapshot)) => snapshot_page(app, state, snapshot, None, palette),
        Some(PortsEvent::Failing(message)) => match state.snapshot() {
            Some(snapshot) => snapshot_page(app, state, snapshot, Some(message.to_string()), palette),
            None => centered(
                column![
                    label(message.to_string(), palette.err),
                    text_button(&tr("Retry"), Some(Message::PortsRetry), Look::Primary, palette),
                ]
                .spacing(MD)
                .align_x(Alignment::Center),
            ),
        },
    }
}

fn tab_title(app: &App, pane: PortsPane) -> String {
    let state = app.ports();
    let (key, count) = match pane {
        PortsPane::Listening => ("gui.ports.tab_listening", state.snapshot().map(|s| s.listening.len())),
        PortsPane::Connections => ("gui.ports.tab_connections", state.snapshot().map(|s| s.connections.len())),
        PortsPane::Interfaces => ("gui.ports.tab_interfaces", state.snapshot().map(|s| s.interfaces.len())),
        PortsPane::Checks => ("gui.ports.tab_checks", Some(usize::from(state.checks.result.is_some()))),
    };
    match count {
        Some(count) => i18n::text_with(key, &[("count", &count.to_string())]),
        None => match pane {
            PortsPane::Listening => tr("Listening"),
            PortsPane::Connections => tr("Connections"),
            PortsPane::Interfaces => tr("Interfaces"),
            PortsPane::Checks => tr("Checks"),
        },
    }
}

fn pane_tab<'a>(title: String, pane: PortsPane, current: PortsPane, palette: &Palette) -> Element<'a, Message> {
    let active = pane == current;
    let text = if active { bold_label(title, palette.fg_bright) } else { label(title, palette.fg_muted) };
    let tab = button(text)
        .padding([SM, SM])
        .style(super::button::flat(palette, palette.fg, true))
        .on_press(Message::PortsViewChosen(pane));
    let edge = if active { palette.accent } else { iced::Color::TRANSPARENT };
    column![tab, container(space()).width(Length::Fill).height(UNDERLINE).style(filled(edge))].into()
}

fn picker<'a>(app: &App, palette: &Palette) -> Element<'a, Message> {
    let current = app.health_target().and_then(|id| app.sessions().by_id(id)).map(|session| session.name.clone());
    pick_list(app.health_session_names(), current, Message::HealthSessionChosen)
        .text_size(13.0)
        .padding([SM, SM])
        .style(super::dropdown::style(palette))
        .menu_style(super::dropdown::menu_style(palette))
        .width(Length::Fixed(PICKER_WIDTH))
        .into()
}

fn header<'a>(app: &App, palette: &Palette) -> Element<'a, Message> {
    let state = app.ports();
    let mut line = row![].spacing(XS).align_y(Alignment::End);
    for pane in [PortsPane::Listening, PortsPane::Connections, PortsPane::Interfaces, PortsPane::Checks] {
        line = line.push(pane_tab(tab_title(app, pane), pane, state.pane, palette));
    }
    line = line.push(container(space()).width(Length::Fill));
    if shows_filter(state.pane) {
        line = line.push(
            container(
                text_input(&tr("Filter by port, address or process"), &state.filter)
                    .style(super::input::style(palette))
                    .on_input(Message::PortsFilterChanged)
                    .size(porthmos_ui::text::BODY)
                    .font(SANS)
                    .width(Length::Fixed(FILTER_WIDTH)),
            )
            .padding([SM, 0.0]),
        );
    }
    container(line).padding([0.0, LG]).width(Length::Fill).into()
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
    controls.push(text_button(
        &tr("Check a port\u{2026}"),
        Some(Message::PortsViewChosen(PortsPane::Checks)),
        Look::Normal,
        palette,
    ));
    let refresh = app.ports().started.filter(|_| app.ports().pane != PortsPane::Checks).map(|_| Message::PortsRefresh);
    controls.push(text_button(&tr("Refresh"), refresh, Look::Normal, palette));
    controls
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

use porthmos_ui::SANS;
use std::{collections::VecDeque, time::Instant};

use iced::widget::{column, container, mouse_area, pick_list, responsive, row, scrollable, space, text_input};
use iced::{Alignment, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{Cpu, HealthProcess, HealthSnapshot, Interface, MonitorState, ProcessSort, UNKNOWN_UID, arranged};

use super::button::{Look, hinted, text_button};
use super::spacing::{MD, SM};
use super::text_fit::fit;
use super::{bold_label, filled, hairline_across, hairline_down, label};
use crate::app::{App, Message};
use crate::geometry::ROW_HEIGHT;
use crate::health_view::{
    ActionState, HISTORY, HealthState, Sample, action_state, disk_text, fraction, memory_text, memory_used,
    percent_text, swap_text, swap_used, uptime_text,
};
use crate::theme::Palette;
use crate::tunnels_view::rate_text;

const SUMMARY_WIDTH: f32 = 460.0;
const NAME_WIDTH: f32 = 104.0;
const METER_WIDTH: f32 = 96.0;
const METER_HEIGHT: f32 = 6.0;
const GRAPH_HEIGHT: f32 = 28.0;
const BAR_WIDTH: f32 = 2.0;
const BAR_GAP: f32 = 1.0;
const GRAPH_WIDTH: f32 = HISTORY as f32 * (BAR_WIDTH + BAR_GAP);
const ALERT_FRACTION: f32 = 0.9;
const STACK_BELOW: f32 = SUMMARY_WIDTH + 340.0;
const PICKER_WIDTH: f32 = 220.0;
const PID_WIDTH: f32 = 64.0;
const USER_WIDTH: f32 = 96.0;
const PERCENT_WIDTH: f32 = 64.0;
const HOST_CELLS: usize = 48;
const NAME_CELLS: usize = 14;
const USER_CELLS: usize = 12;
const COMMAND_CELLS: usize = 200;
const UNKNOWN: &str = "\u{2026}";

pub fn shows_session_picker(app: &App) -> bool {
    app.health_session_names().len() >= 2
}

pub fn shown<'a>(state: &HealthState, snapshot: &'a HealthSnapshot) -> Vec<&'a HealthProcess> {
    arranged(&snapshot.processes, state.sort, &state.filter, state.selected)
}

fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

#[derive(Debug, Clone, Copy)]
pub enum Gauge {
    Load,
    Space,
}

pub fn load_word(gauge: Gauge, used: f32) -> Option<String> {
    (used >= ALERT_FRACTION).then(|| match gauge {
        Gauge::Load => tr("High"),
        Gauge::Space => tr("Full"),
    })
}

pub fn meter_color(palette: &Palette) -> iced::Color {
    palette.idle
}

pub fn stacks_summary(width: f32) -> bool {
    width < STACK_BELOW
}

fn meter<'a>(used: f32, palette: &Palette) -> Element<'a, Message> {
    let used = used.clamp(0.0, 1.0);
    let fill = filled(meter_color(palette));
    let bar = container(space()).width(METER_WIDTH * used).height(METER_HEIGHT).style(fill);
    container(bar).width(METER_WIDTH).height(METER_HEIGHT).style(filled(palette.line)).into()
}

fn stat_row<'a>(name: &str, used: Option<(Gauge, f32)>, value: String, palette: &Palette) -> Element<'a, Message> {
    let word = used.and_then(|(gauge, used)| load_word(gauge, used));
    let bar: Element<Message> = match used {
        Some((_, used)) => meter(used, palette),
        None => container(space()).width(METER_WIDTH).height(METER_HEIGHT).into(),
    };
    let short = fit(name, NAME_CELLS).to_string();
    let cut = short != name;
    let shown: Element<Message> = container(label(short, palette.fg_muted)).width(NAME_WIDTH).clip(true).into();
    let name = if cut {
        container(hinted(shown, name.to_string(), iced::widget::tooltip::Position::Top, palette))
            .width(NAME_WIDTH)
            .into()
    } else {
        shown
    };
    let mut line = row![name, bar, label(value, palette.fg_bright)].spacing(SM).align_y(Alignment::Center);
    if let Some(word) = word {
        line = line.push(label(word, palette.fg_muted));
    }
    line.into()
}

pub fn bar_height(value: f32) -> f32 {
    (value.clamp(0.0, 1.0) * GRAPH_HEIGHT).max(1.0)
}

pub fn of_peak(values: &[Option<u64>]) -> (u64, Vec<Option<f32>>) {
    let peak = values.iter().flatten().copied().max().unwrap_or(0);
    let scaled = values.iter().map(|value| value.map(|value| fraction(value, peak))).collect();
    (peak, scaled)
}

pub fn span_text(history: &VecDeque<Sample>) -> Option<String> {
    let (first, last) = (history.front()?, history.back()?);
    let seconds = last.at.saturating_duration_since(first.at).as_secs();
    let (key, count) = if seconds < 60 { ("seconds", seconds) } else { ("minutes", seconds / 60) };
    (history.len() > 1).then(|| {
        i18n::plural_with(&format!("gui.health.history_{key}"), count as usize, &[("count", &count.to_string())])
    })
}

fn graph<'a>(values: Vec<Option<f32>>, peak: String, palette: &Palette) -> Element<'a, Message> {
    let empty = HISTORY.saturating_sub(values.len());
    let mut bars = row![space().width(empty as f32 * (BAR_WIDTH + BAR_GAP))].align_y(Alignment::End);
    for value in values {
        let bar: Element<Message> = match value {
            Some(value) => {
                container(space()).width(BAR_WIDTH).height(bar_height(value)).style(filled(meter_color(palette))).into()
            }
            None => space().width(BAR_WIDTH).into(),
        };
        bars = bars.push(row![bar, space().width(BAR_GAP)].align_y(Alignment::End));
    }
    let area = container(bars)
        .width(GRAPH_WIDTH)
        .height(GRAPH_HEIGHT)
        .align_y(alignment::Vertical::Bottom)
        .style(filled(palette.surface));
    let indent = space().width(NAME_WIDTH);
    let peak = label(i18n::text_with("gui.health.peak", &[("value", &peak)]), palette.fg_dim);
    row![indent, area, peak].spacing(SM).align_y(Alignment::Center).into()
}

fn share_graph<'a>(values: Vec<Option<f32>>, palette: &Palette) -> Element<'a, Message> {
    let peak = values.iter().flatten().copied().reduce(f32::max);
    graph(values, percent_text(peak.map(|peak| peak * 100.0)), palette)
}

fn cores_text(cores: Option<u32>) -> String {
    cores.map_or_else(|| UNKNOWN.to_string(), |cores| i18n::plural("gui.health.cores", cores as usize))
}

pub fn cpu_text(cpu: &Cpu) -> String {
    format!("{} \u{b7} {}", percent_text(cpu.percent), cores_text(cpu.cores))
}

pub fn rates_text(interface: &Interface) -> String {
    let rate = |value: Option<u64>| value.map_or_else(|| UNKNOWN.to_string(), rate_text);
    let (down, up) = (rate(interface.rx_per_second), rate(interface.tx_per_second));
    i18n::text_with("gui.health.rates", &[("down", &down), ("up", &up)])
}

fn summary<'a>(snapshot: &HealthSnapshot, history: &VecDeque<Sample>, palette: &Palette) -> Element<'a, Message> {
    let graphed = history.len() > 1;
    let host = &snapshot.host;
    let name = host.hostname.clone().unwrap_or_else(|| UNKNOWN.to_string());
    let details: Vec<String> =
        [host.os.clone(), host.kernel.clone(), host.uptime_seconds.map(uptime_text)].into_iter().flatten().collect();
    let mut lines = column![bold_label(fit(&name, HOST_CELLS), palette.fg_bright)].spacing(SM);
    if !details.is_empty() {
        lines = lines.push(label(fit(&details.join(" \u{b7} "), HOST_CELLS), palette.fg_muted));
    }
    if !snapshot.problems.is_empty() {
        lines = lines.push(label(i18n::text("gui.health.partial"), palette.fg_dim));
    }
    lines = lines.push(stat_row(
        &tr("CPU"),
        snapshot.cpu.percent.map(|percent| (Gauge::Load, percent / 100.0)),
        cpu_text(&snapshot.cpu),
        palette,
    ));
    if graphed {
        lines = lines.push(share_graph(history.iter().map(|sample| sample.cpu).collect(), palette));
    }
    if let Some(load) = snapshot.load {
        let values = [
            ("one", format!("{:.2}", load.one)),
            ("five", format!("{:.2}", load.five)),
            ("fifteen", format!("{:.2}", load.fifteen)),
        ];
        let values: Vec<(&str, &str)> = values.iter().map(|(key, value)| (*key, value.as_str())).collect();
        lines = lines.push(label(i18n::text_with("gui.health.load", &values), palette.fg_muted));
    }
    if let Some(memory) = snapshot.memory {
        lines = lines.push(stat_row(
            &tr("Memory"),
            Some((Gauge::Load, fraction(memory_used(&memory), memory.total))),
            memory_text(&memory),
            palette,
        ));
        if graphed {
            lines = lines.push(share_graph(history.iter().map(|sample| sample.memory).collect(), palette));
        }
        if let Some(text) = swap_text(&memory) {
            lines = lines.push(stat_row(
                &tr("Swap"),
                Some((Gauge::Space, fraction(swap_used(&memory), memory.swap_total))),
                text,
                palette,
            ));
        }
    }
    if !snapshot.disks.is_empty() {
        lines = lines.push(bold_label(tr("Disks"), palette.fg));
        for disk in &snapshot.disks {
            lines = lines.push(stat_row(
                &disk.mount,
                Some((Gauge::Space, fraction(disk.used, disk.total))),
                disk_text(disk),
                palette,
            ));
        }
    }
    if !snapshot.interfaces.is_empty() {
        lines = lines.push(bold_label(tr("Network"), palette.fg));
        if graphed {
            let (peak, values) = of_peak(&history.iter().map(|sample| sample.network).collect::<Vec<_>>());
            lines = lines.push(graph(values, rate_text(peak), palette));
        }
        for interface in &snapshot.interfaces {
            lines = lines.push(stat_row(&interface.name, None, rates_text(interface), palette));
        }
    }
    if let Some(span) = span_text(history) {
        lines = lines.push(label(span, palette.fg_dim));
    }
    scrollable(container(lines).padding(MD))
        .style(super::scroll::style(palette))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn user_text(process: &HealthProcess) -> String {
    match (&process.user, process.uid) {
        (Some(user), _) => user.clone(),
        (None, UNKNOWN_UID) => UNKNOWN.to_string(),
        (None, uid) => uid.to_string(),
    }
}

fn cell<'a>(text: String, width: f32, color: iced::Color) -> Element<'a, Message> {
    container(label(text, color)).width(width).clip(true).into()
}

fn process_row<'a>(process: &HealthProcess, selected: bool, dimmed: bool, palette: &Palette) -> Element<'a, Message> {
    let color = row_color(selected, dimmed, palette);
    let background = if selected { palette.row_focus } else { palette.bg };
    let line = row![
        cell(process.pid.to_string(), PID_WIDTH, color),
        cell(fit(&user_text(process), USER_CELLS).to_string(), USER_WIDTH, color),
        cell(percent_text(process.cpu_percent), PERCENT_WIDTH, color),
        cell(percent_text(Some(process.memory_percent)), PERCENT_WIDTH, color),
        container(label(fit(&process.command, COMMAND_CELLS), color)).width(Length::Fill).clip(true),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    mouse_area(
        container(line)
            .padding([0.0, MD])
            .width(Length::Fill)
            .height(ROW_HEIGHT)
            .align_y(alignment::Vertical::Center)
            .style(filled(background)),
    )
    .on_press(Message::HealthProcessSelected(process.pid))
    .into()
}

fn sort_button<'a>(title: String, sort: ProcessSort, current: ProcessSort, palette: &Palette) -> Element<'a, Message> {
    let look = if sort == current { Look::Chosen } else { Look::Normal };
    text_button(&title, Some(Message::HealthSortChosen(sort)), look, palette)
}

pub fn row_color(selected: bool, dimmed: bool, palette: &Palette) -> iced::Color {
    if dimmed {
        palette.fg_dim
    } else if selected {
        palette.fg_focus
    } else {
        palette.fg
    }
}

pub fn action_press(
    state: &HealthState, snapshot: &HealthSnapshot, message: Message, now: Instant,
) -> (Option<Message>, Option<String>) {
    if state.failing() {
        return (None, Some(i18n::text("gui.health.retry_first")));
    }
    if state.list_is_old(now) {
        return (None, Some(i18n::text("gui.health.list_is_old")));
    }
    match action_state(snapshot, state.selected) {
        ActionState::Allowed => (Some(message), None),
        ActionState::NeedsRoot => (None, Some(tr("Needs root to change this process"))),
        ActionState::NoSelection => (None, None),
    }
}

fn action_button<'a>(
    title: String, message: Message, app: &App, snapshot: &HealthSnapshot, palette: &Palette,
) -> Element<'a, Message> {
    let (press, reason) = action_press(app.health(), snapshot, message, Instant::now());
    let button = text_button(&title, press, Look::Normal, palette);
    match reason {
        Some(reason) => hinted(button, reason, iced::widget::tooltip::Position::Top, palette),
        None => button,
    }
}

fn actions<'a>(app: &App, snapshot: &HealthSnapshot, palette: &Palette) -> Element<'a, Message> {
    row![
        action_button(tr("Terminate"), Message::HealthTerminateRequested, app, snapshot, palette),
        action_button(tr("Force kill"), Message::HealthKillRequested, app, snapshot, palette),
        action_button(tr("Renice\u{2026}"), Message::HealthReniceRequested, app, snapshot, palette),
    ]
    .spacing(SM)
    .into()
}

fn processes<'a>(app: &'a App, snapshot: &'a HealthSnapshot, dimmed: bool, palette: &Palette) -> Element<'a, Message> {
    let state = app.health();
    let filter = text_input(&tr("Filter processes"), &state.filter)
        .style(super::input::style(palette))
        .on_input(Message::HealthFilterChanged)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill);
    let bar = row![
        filter,
        sort_button(tr("CPU"), ProcessSort::Cpu, state.sort, palette),
        sort_button(tr("Memory"), ProcessSort::Memory, state.sort, palette),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    let head = row![
        cell(tr("PID"), PID_WIDTH, palette.fg_dim),
        cell(tr("User"), USER_WIDTH, palette.fg_dim),
        cell(tr("CPU"), PERCENT_WIDTH, palette.fg_dim),
        cell(tr("Memory"), PERCENT_WIDTH, palette.fg_dim),
        container(label(tr("Command"), palette.fg_dim)).width(Length::Fill),
    ]
    .spacing(SM);
    let mut rows = column![];
    for process in shown(state, snapshot) {
        rows = rows.push(process_row(process, state.selected == Some(process.pid), dimmed, palette));
    }
    column![
        container(bar).padding([SM, MD]).width(Length::Fill),
        container(actions(app, snapshot, palette)).padding([0.0, MD]).width(Length::Fill),
        container(head).padding([0.0, MD]).width(Length::Fill),
        scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill),
    ]
    .width(Length::Fill)
    .into()
}

fn failing_bar<'a>(message: String, palette: &Palette) -> Element<'a, Message> {
    let notice = hinted(
        label(i18n::text("gui.health.updating_failed"), palette.err).into(),
        message,
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let line = row![notice, text_button(&tr("Retry"), Some(Message::HealthRetry), Look::Primary, palette)]
        .spacing(SM)
        .align_y(Alignment::Center);
    container(line).padding([SM, MD]).width(Length::Fill).into()
}

pub fn summary_palette(palette: &Palette, failing: bool) -> Palette {
    if failing { dimmed(palette) } else { *palette }
}

fn dimmed(palette: &Palette) -> Palette {
    Palette {
        fg: palette.fg_dim,
        fg_muted: palette.fg_dim,
        fg_bright: palette.fg_dim,
        accent: palette.fg_dim,
        err: palette.fg_dim,
        ..*palette
    }
}

fn snapshot_page<'a>(
    app: &'a App, snapshot: &'a HealthSnapshot, failure: Option<String>, palette: &Palette,
) -> Element<'a, Message> {
    let summary_palette = summary_palette(palette, failure.is_some());
    let mut page = column![];
    if let Some(message) = failure.clone() {
        page = page.push(failing_bar(message, palette));
    }
    let palette = *palette;
    let failing = failure.is_some();
    let columns = responsive(move |size| {
        let summary = summary(snapshot, &app.health().history, &summary_palette);
        let processes = processes(app, snapshot, failing, &palette);
        if stacks_summary(size.width) {
            column![summary, hairline_across(&palette), processes].into()
        } else {
            row![container(summary).width(SUMMARY_WIDTH), hairline_down(&palette), processes].into()
        }
    });
    page.push(columns).width(Length::Fill).height(Length::Fill).into()
}

fn body<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.health();
    match &state.state {
        None => centered(label(i18n::text("gui.health.loading"), palette.fg_dim)),
        Some(MonitorState::Unavailable(message)) => centered(label(message.to_string(), palette.fg_dim)),
        Some(MonitorState::Snapshot(snapshot)) => snapshot_page(app, snapshot, None, palette),
        Some(MonitorState::Failing(message)) => match state.snapshot() {
            Some(snapshot) => snapshot_page(app, snapshot, Some(message.to_string()), palette),
            None => centered(
                column![
                    label(message.to_string(), palette.err),
                    text_button(&tr("Retry"), Some(Message::HealthRetry), Look::Primary, palette),
                ]
                .spacing(MD)
                .align_x(Alignment::Center),
            ),
        },
    }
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

pub fn controls(app: &App) -> Vec<Element<'_, Message>> {
    let palette = app.palette();
    if app.health_target().is_none() {
        return Vec::new();
    }
    let mut controls = Vec::new();
    if shows_session_picker(app) {
        controls.push(picker(app, palette));
    }
    let refresh = app.health().started.map(|_| Message::HealthRefresh);
    controls.push(text_button(&tr("Refresh"), refresh, Look::Normal, palette));
    controls
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    if app.health_target().is_none() {
        return centered(label(tr("Connect to a server first"), palette.fg_dim));
    }
    column![container(body(app, palette)).width(Length::Fill).height(Length::Fill),].into()
}

#[cfg(test)]
mod tests;

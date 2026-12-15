use porthmos_ui::{SANS, SANS_SEMIBOLD};
use std::{collections::VecDeque, time::Instant};

use iced::widget::{column, container, mouse_area, pick_list, responsive, row, scrollable, space, text, text_input};
use iced::{Alignment, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    ActiveState, HealthProcess, HealthSnapshot, MonitorState, ProcessSort, UNKNOWN_UID, arranged, size_text,
};

use super::button::{Look, hinted, text_button};
use super::server_header::{card, link, segmented};
use super::spacing::{MD, SM, XS};
use super::text_fit::fit;
use super::{bold_label, filled, hairline_across, label};
use crate::app::{App, Message};
use crate::geometry::ROW_HEIGHT;
use crate::health_view::{
    ActionState, HISTORY, HealthState, Reveal, Sample, Warning, action_state, disks_shown, fraction, interfaces_shown,
    is_kernel_thread, memory_used, percent_text, swap_used, warnings,
};
use crate::theme::Palette;
use crate::view::format::rate_text;
use crate::workspace::HealthSection;

const SUMMARY_WIDTH: f32 = 420.0;
const METER_HEIGHT: f32 = 6.0;
const SPARK_HEIGHT: f32 = 28.0;
const SPARK_GAP: f32 = 1.0;
const VALUE_SIZE: f32 = 22.0;
const STACK_BELOW: f32 = SUMMARY_WIDTH + 360.0;
const PICKER_WIDTH: f32 = 220.0;
const PID_WIDTH: f32 = 64.0;
const USER_WIDTH: f32 = 80.0;
const PERCENT_WIDTH: f32 = 56.0;
const MOUNT_WIDTH: f32 = 128.0;
const MOUNT_CELLS: usize = 16;
const AMOUNT_WIDTH: f32 = 112.0;
const GLANCE_NAME_WIDTH: f32 = 112.0;
const IFACE_WIDTH: f32 = 96.0;
const USER_CELLS: usize = 10;
const COMMAND_CELLS: usize = 200;
const ACTION_SLOT: f32 = 240.0;
const LIVE_SECONDS: [u64; 2] = [2, 10];
const UNKNOWN: &str = "\u{2026}";

pub fn shows_session_picker(app: &App) -> bool {
    app.health_session_names().len() >= 2
}

pub fn shown<'a>(state: &HealthState, snapshot: &'a HealthSnapshot) -> Vec<&'a HealthProcess> {
    let mut rows = arranged(&snapshot.processes, state.sort, &state.filter, state.selected);
    if !state.show_kernel {
        rows.retain(|process| !is_kernel_thread(process) || state.selected == Some(process.pid));
    }
    rows
}

fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

pub fn meter_color(palette: &Palette) -> iced::Color {
    palette.accent
}

pub fn stacks_summary(width: f32) -> bool {
    width < STACK_BELOW
}

fn meter<'a>(used: f32, color: iced::Color, palette: &Palette) -> Element<'a, Message> {
    let used = used.clamp(0.0, 1.0);
    let portion = |part: f32| Length::FillPortion((part * 1000.0).round() as u16);
    let fill = container(space()).width(portion(used)).height(METER_HEIGHT).style(filled(color));
    let rest = space().width(portion(1.0 - used));
    container(row![fill, rest]).width(Length::Fill).height(METER_HEIGHT).style(filled(palette.line)).into()
}

pub fn bar_height(value: f32) -> f32 {
    (value.clamp(0.0, 1.0) * SPARK_HEIGHT).max(1.0)
}

pub fn of_peak(values: &[Option<u64>]) -> (u64, Vec<Option<f32>>) {
    let peak = values.iter().flatten().copied().max().unwrap_or(0);
    let scaled = values.iter().map(|value| value.map(|value| fraction(value, peak))).collect();
    (peak, scaled)
}

fn sparkline<'a>(values: Vec<Option<f32>>, palette: &Palette) -> Element<'a, Message> {
    let empty = HISTORY.saturating_sub(values.len());
    let mut bars = row![].spacing(SPARK_GAP).align_y(Alignment::End).width(Length::Fill);
    for _ in 0..empty {
        bars = bars.push(space().width(Length::FillPortion(1)));
    }
    for value in values {
        let bar: Element<Message> = match value {
            Some(value) => container(space())
                .width(Length::FillPortion(1))
                .height(bar_height(value))
                .style(filled(meter_color(palette)))
                .into(),
            None => space().width(Length::FillPortion(1)).into(),
        };
        bars = bars.push(bar);
    }
    container(bars).width(Length::Fill).height(SPARK_HEIGHT).align_y(alignment::Vertical::Bottom).into()
}

fn cores_text(cores: Option<u32>) -> String {
    cores.map_or_else(|| UNKNOWN.to_string(), |cores| i18n::plural("gui.health.cores", cores as usize))
}

pub fn cpu_sub(history: &VecDeque<Sample>) -> String {
    let peak = history.iter().filter_map(|sample| sample.cpu).reduce(f32::max);
    let seconds = history
        .front()
        .zip(history.back())
        .map_or(0, |(first, last)| last.at.saturating_duration_since(first.at).as_secs());
    i18n::text_with(
        "gui.health.cpu_sub",
        &[("peak", &percent_text(peak.map(|peak| peak * 100.0))), ("seconds", &seconds.to_string())],
    )
}

pub fn load_sub(snapshot: &HealthSnapshot) -> String {
    let load = snapshot.load.map(|load| (format!("{:.2}", load.five), format!("{:.2}", load.fifteen)));
    let (five, fifteen) = load.unwrap_or_else(|| (UNKNOWN.to_string(), UNKNOWN.to_string()));
    let values = [("five", five.as_str()), ("fifteen", fifteen.as_str()), ("cores", &cores_text(snapshot.cpu.cores))];
    i18n::text_with("gui.health.load_sub", &values)
}

fn percent_of(used: u64, total: u64) -> String {
    ((fraction(used, total) * 100.0).round() as u32).to_string()
}

fn caption<'a>(title: String, palette: &Palette) -> Element<'a, Message> {
    label(title, palette.fg_dim).into()
}

fn big<'a>(value: String, palette: &Palette) -> Element<'a, Message> {
    text(value).size(VALUE_SIZE).font(SANS_SEMIBOLD).color(palette.fg_bright).into()
}

fn figure<'a>(value: String, sub: String, palette: &Palette) -> Element<'a, Message> {
    row![big(value, palette), label(sub, palette.fg_dim)].spacing(SM).align_y(Alignment::End).into()
}

fn metric<'a>(
    title: String, value: String, sub: String, below: Element<'a, Message>, palette: &Palette,
) -> Element<'a, Message> {
    card(column![caption(title, palette), figure(value, sub, palette), below].spacing(SM), palette)
}

fn cards<'a>(snapshot: &HealthSnapshot, history: &VecDeque<Sample>, palette: &Palette) -> Element<'a, Message> {
    let spark = |values: Vec<Option<f32>>| sparkline(values, palette);
    let cpu = metric(
        tr("CPU"),
        percent_text(snapshot.cpu.percent),
        cpu_sub(history),
        spark(history.iter().map(|sample| sample.cpu).collect()),
        palette,
    );
    let load_value = snapshot.load.map_or_else(|| UNKNOWN.to_string(), |load| format!("{:.2}", load.one));
    let load = metric(
        tr("Load (1 \u{b7} 5 \u{b7} 15 min)"),
        load_value,
        load_sub(snapshot),
        spark(history.iter().map(|sample| sample.load).collect()),
        palette,
    );
    let memory = match snapshot.memory {
        Some(memory) => {
            let used = memory_used(&memory);
            let swap = if memory.swap_total == 0 {
                i18n::text("gui.health.no_swap")
            } else {
                let percent = percent_of(swap_used(&memory), memory.swap_total);
                i18n::text_with("gui.health.swap_used", &[("percent", &percent)])
            };
            let sub = i18n::text_with(
                "gui.health.memory_sub",
                &[("total", &size_text(memory.total)), ("percent", &percent_of(used, memory.total)), ("swap", &swap)],
            );
            let available = i18n::text_with("gui.health.available", &[("size", &size_text(memory.available))]);
            let below =
                column![meter(fraction(used, memory.total), palette.accent, palette), label(available, palette.fg_dim)]
                    .spacing(XS);
            metric(tr("Memory"), size_text(used), sub, below.into(), palette)
        }
        None => metric(tr("Memory"), UNKNOWN.to_string(), String::new(), space().into(), palette),
    };
    let rate = |value: Option<u64>| value.map_or_else(|| UNKNOWN.to_string(), rate_text);
    let (down, up) = snapshot.interfaces.iter().filter(|interface| interface.name != "lo").fold(
        (None, None),
        |(down, up): (Option<u64>, Option<u64>), interface| {
            let add = |total: Option<u64>, value: Option<u64>| match (total, value) {
                (Some(total), Some(value)) => Some(total.saturating_add(value)),
                (None, value) => value,
                (total, None) => total,
            };
            (add(down, interface.rx_per_second), add(up, interface.tx_per_second))
        },
    );
    let (_, network_values) = of_peak(&history.iter().map(|sample| sample.network).collect::<Vec<_>>());
    let network = metric(
        tr("Network"),
        format!("\u{2193} {}", rate(down)),
        format!("\u{2191} {}", rate(up)),
        spark(network_values),
        palette,
    );
    row![cpu, load, memory, network].spacing(MD).width(Length::Fill).into()
}

fn warning_strip<'a>(app: &App, snapshot: &HealthSnapshot, palette: &Palette) -> Option<Element<'a, Message>> {
    let failed = app
        .services()
        .snapshot()
        .map_or(0, |services| services.units.iter().filter(|unit| unit.active == ActiveState::Failed).count());
    let found = warnings(snapshot, failed);
    if found.is_empty() {
        return None;
    }
    let mut lines = column![].spacing(XS);
    for (index, warning) in found.iter().enumerate() {
        let (text, action) = match warning {
            Warning::DiskFull { mount, used, total } => (
                i18n::text_with(
                    "gui.health.warning_disk",
                    &[
                        ("mount", mount),
                        ("percent", &percent_of(*used, *total)),
                        ("used", &size_text(*used)),
                        ("total", &size_text(*total)),
                    ],
                ),
                link(tr("Show files"), Message::HealthMountShown(mount.clone()), palette),
            ),
            Warning::FailedServices(count) => (
                i18n::plural("gui.health.warning_failed", *count),
                link(tr("Show services"), Message::HealthSectionChosen(HealthSection::Services), palette),
            ),
        };
        let lead: Element<Message> = if index == 0 {
            bold_label(format!("\u{25b2} {}", i18n::plural("gui.health.warnings", found.len())), palette.warn).into()
        } else {
            space().into()
        };
        let lead = container(lead).width(GLANCE_NAME_WIDTH + SM + XS * 4.0);
        let line = row![lead, label(text, palette.warn), space().width(Length::Fill), action]
            .spacing(SM)
            .align_y(Alignment::Center);
        lines = lines.push(line);
    }
    Some(card(lines, palette))
}

fn disk_row<'a>(disk: &porthmos_core::Disk, palette: &Palette) -> Element<'a, Message> {
    let used = fraction(disk.used, disk.total);
    let alert = used >= crate::health_view::DISK_ALERT;
    let color = if alert { palette.warn } else { palette.accent };
    let mount: Element<Message> =
        container(label(fit(&disk.mount, MOUNT_CELLS), if alert { palette.warn } else { palette.fg }))
            .width(MOUNT_WIDTH)
            .clip(true)
            .into();
    let mount = if fit(&disk.mount, MOUNT_CELLS) != disk.mount {
        hinted(mount, disk.mount.clone(), iced::widget::tooltip::Position::Top, palette)
    } else {
        mount
    };
    let amount = if alert {
        format!("{}% {}", percent_of(disk.used, disk.total), tr("full"))
    } else {
        format!("{} / {}", size_text(disk.used), size_text(disk.total))
    };
    let amount = container(label(amount, if alert { palette.warn } else { palette.fg })).width(AMOUNT_WIDTH);
    row![mount, meter(used, color, palette), amount.align_x(alignment::Horizontal::Right)]
        .spacing(SM)
        .align_y(Alignment::Center)
        .into()
}

fn heading_line<'a>(title: String, note: Option<String>, palette: &Palette) -> Element<'a, Message> {
    let mut line = row![bold_label(title, palette.fg_bright), space().width(Length::Fill)].align_y(Alignment::Center);
    if let Some(note) = note {
        line = line.push(label(note, palette.fg_dim));
    }
    line.into()
}

fn reveal_note<'a>(
    hidden: usize, key: &str, all: bool, reveal: Reveal, palette: &Palette,
) -> Option<Element<'a, Message>> {
    if hidden == 0 && !all {
        return None;
    }
    let toggle = |title: String| link(title, Message::HealthRevealToggled(reveal), palette);
    Some(if all {
        toggle(tr("Show less"))
    } else {
        let text = i18n::plural_with(key, hidden, &[("count", &hidden.to_string())]);
        row![label(text, palette.fg_dim), label("\u{b7}", palette.fg_dim), toggle(tr("Show all"))]
            .spacing(XS)
            .align_y(Alignment::Center)
            .into()
    })
}

fn disks_card<'a>(snapshot: &HealthSnapshot, state: &HealthState, palette: &Palette) -> Option<Element<'a, Message>> {
    if snapshot.disks.is_empty() {
        return None;
    }
    let (shown, hidden) = disks_shown(&snapshot.disks, state.show_empty_mounts);
    let count = i18n::plural("gui.health.mounts", snapshot.disks.len());
    let mut lines = column![heading_line(tr("Disks"), Some(count), palette)].spacing(SM);
    for disk in shown {
        lines = lines.push(disk_row(disk, palette));
    }
    let empty = snapshot.disks.iter().any(|disk| disk.total == 0);
    if empty
        && let Some(note) =
            reveal_note(hidden, "gui.health.empty_hidden", state.show_empty_mounts, Reveal::EmptyMounts, palette)
    {
        lines = lines.push(note);
    }
    Some(card(lines, palette))
}

fn interfaces_card<'a>(
    snapshot: &HealthSnapshot, state: &HealthState, palette: &Palette,
) -> Option<Element<'a, Message>> {
    if snapshot.interfaces.is_empty() {
        return None;
    }
    let (shown, hidden) = interfaces_shown(&snapshot.interfaces, state.show_idle);
    let mut lines = column![heading_line(tr("Interfaces"), None, palette)].spacing(SM);
    let rate = |value: Option<u64>| value.map_or_else(|| UNKNOWN.to_string(), rate_text);
    for interface in shown {
        let color = if crate::health_view::is_idle(interface) { palette.fg_dim } else { palette.fg };
        lines = lines.push(
            row![
                container(label(interface.name.clone(), color)).width(IFACE_WIDTH),
                container(label(format!("\u{2193} {}", rate(interface.rx_per_second)), color)).width(Length::Fill),
                container(label(format!("\u{2191} {}", rate(interface.tx_per_second)), color)).width(Length::Fill),
            ]
            .spacing(SM),
        );
    }
    let idle = snapshot.interfaces.iter().any(crate::health_view::is_idle);
    if idle {
        let note = if state.show_idle {
            link(tr("Show less"), Message::HealthRevealToggled(Reveal::IdleInterfaces), palette)
        } else {
            let text = i18n::text_with("gui.health.idle_hidden", &[("count", &hidden.to_string())]);
            link(text, Message::HealthRevealToggled(Reveal::IdleInterfaces), palette)
        };
        lines = lines.push(note);
    }
    Some(card(lines, palette))
}

fn glance_row<'a>(
    name: String, value: Element<'a, Message>, section: Message, palette: &Palette,
) -> Element<'a, Message> {
    let line = row![container(label(name, palette.fg)).width(GLANCE_NAME_WIDTH + MD * 2.0), value]
        .spacing(SM)
        .align_y(Alignment::Center);
    mouse_area(container(line).width(Length::Fill).height(ROW_HEIGHT).align_y(alignment::Vertical::Center))
        .on_press(section)
        .into()
}

fn count_text(key: &str, count: usize) -> String {
    i18n::text_with(key, &[("count", &count.to_string())])
}

fn glance_card<'a>(app: &App, palette: &Palette) -> Element<'a, Message> {
    let unknown = || label(UNKNOWN, palette.fg_dim).into();
    let services: Element<Message> = match app.services().snapshot() {
        Some(snapshot) => {
            let running = snapshot.units.iter().filter(|unit| unit.sub == "running").count();
            let failed = snapshot.units.iter().filter(|unit| unit.active == ActiveState::Failed).count();
            let failing = if failed > 0 { palette.err } else { palette.fg };
            row![
                label(format!("\u{25cf} {}", count_text("gui.server.summary_running", running)), palette.ok),
                label("\u{b7}", palette.fg_dim),
                label(count_text("gui.server.summary_failed", failed), failing),
            ]
            .spacing(XS)
            .into()
        }
        None => unknown(),
    };
    let ports: Element<Message> = match app.ports().snapshot() {
        Some(snapshot) => {
            let open =
                snapshot.listening.iter().filter(|socket| crate::ports_view::reaches_network(&socket.local)).count();
            let text = format!(
                "{} \u{b7} {}",
                count_text("gui.server.summary_listening", snapshot.listening.len()),
                count_text("gui.server.summary_open", open)
            );
            label(text, palette.fg).into()
        }
        None => unknown(),
    };
    let containers: Element<Message> = match app.containers().snapshot() {
        Some(snapshot) => {
            let live: Vec<&str> =
                snapshot.containers.iter().filter(|c| c.state.is_live()).map(|c| c.name.as_str()).collect();
            let text = if live.is_empty() {
                count_text("gui.server.summary_running", 0)
            } else {
                i18n::text_with(
                    "gui.health.glance_running_named",
                    &[("count", &live.len().to_string()), ("names", &live.join(", "))],
                )
            };
            label(format!("\u{25cf} {text}"), if live.is_empty() { palette.fg_dim } else { palette.ok }).into()
        }
        None => unknown(),
    };
    let tunnels = label(
        count_text("gui.health.glance_open", app.features().summary(crate::features::TUNNELS).active),
        palette.fg,
    )
    .into();
    let lines = column![
        heading_line(tr("At a glance"), None, palette),
        glance_row(tr("Services"), services, Message::HealthSectionChosen(HealthSection::Services), palette),
        glance_row(tr("Ports"), ports, Message::HealthSectionChosen(HealthSection::Ports), palette),
        glance_row(tr("Containers"), containers, Message::HealthSectionChosen(HealthSection::Containers), palette),
        glance_row(
            tr("Tunnels"),
            tunnels,
            Message::ActionRequested(crate::shortcuts::Action::Feature(crate::features::TUNNELS, "show_tunnels")),
            palette
        ),
    ]
    .spacing(XS);
    card(lines, palette)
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
    let button = super::button::compact_button(&title, press, palette);
    match reason {
        Some(reason) => hinted(button, reason, iced::widget::tooltip::Position::Top, palette),
        None => button,
    }
}

fn row_actions<'a>(app: &App, snapshot: &HealthSnapshot, palette: &Palette) -> Element<'a, Message> {
    let more = super::button::compact_button(
        "\u{2026}",
        (action_state(snapshot, app.health().selected) == ActionState::Allowed).then_some(Message::HealthKillRequested),
        palette,
    );
    let more = hinted(more, tr("Force kill"), iced::widget::tooltip::Position::Top, palette);
    row![
        action_button(tr("Terminate"), Message::HealthTerminateRequested, app, snapshot, palette),
        action_button(tr("Renice\u{2026}"), Message::HealthReniceRequested, app, snapshot, palette),
        more,
    ]
    .spacing(XS)
    .align_y(Alignment::Center)
    .into()
}

fn process_row<'a>(
    app: &App, snapshot: &HealthSnapshot, process: &HealthProcess, selected: bool, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let color = row_color(selected, dimmed, palette);
    let background = if selected { palette.row_focus } else { palette.surface };
    let tail: Element<Message> = if selected && !dimmed {
        container(row_actions(app, snapshot, palette)).width(ACTION_SLOT).align_x(alignment::Horizontal::Right).into()
    } else {
        space().width(0).into()
    };
    let line = row![
        cell(process.pid.to_string(), PID_WIDTH, color),
        cell(fit(&user_text(process), USER_CELLS).to_string(), USER_WIDTH, color),
        cell(percent_text(process.cpu_percent), PERCENT_WIDTH, color),
        cell(percent_text(Some(process.memory_percent)), PERCENT_WIDTH, color),
        container(label(fit(&process.command, COMMAND_CELLS), color)).width(Length::Fill).clip(true),
        tail,
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    mouse_area(
        container(line)
            .padding([0.0, SM])
            .width(Length::Fill)
            .height(ROW_HEIGHT + SM)
            .align_y(alignment::Vertical::Center)
            .style(filled(background)),
    )
    .on_press(Message::HealthProcessSelected(process.pid))
    .into()
}

fn sort_choices(current: ProcessSort, palette: &Palette) -> Element<'static, Message> {
    segmented(
        vec![
            (tr("CPU"), Message::HealthSortChosen(ProcessSort::Cpu), current == ProcessSort::Cpu),
            (tr("Memory"), Message::HealthSortChosen(ProcessSort::Memory), current == ProcessSort::Memory),
        ],
        palette,
    )
}

fn processes_card<'a>(
    app: &'a App, snapshot: &'a HealthSnapshot, dimmed: bool, palette: &Palette,
) -> Element<'a, Message> {
    let state = app.health();
    let kernel = snapshot.processes.iter().filter(|process| is_kernel_thread(process)).count();
    let note = if kernel > 0 && !state.show_kernel {
        i18n::text_with("gui.health.process_count", &[("count", &snapshot.processes.len().to_string())])
    } else {
        i18n::text_with("gui.health.process_count_all", &[("count", &snapshot.processes.len().to_string())])
    };
    let filter = text_input(&tr("Filter processes"), &state.filter)
        .style(super::input::style(palette))
        .on_input(Message::HealthFilterChanged)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fixed(240.0));
    let title = row![bold_label(tr("Processes"), palette.fg_bright), label(note, palette.fg_dim)]
        .spacing(SM)
        .align_y(Alignment::Center);
    let top = row![title, space().width(Length::Fill), filter, sort_choices(state.sort, palette)]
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
        rows = rows.push(process_row(app, snapshot, process, state.selected == Some(process.pid), dimmed, palette));
    }
    let mut footer = row![label(i18n::text("gui.health.process_hint"), palette.fg_dim)].spacing(SM);
    if kernel > 0 {
        let title = if state.show_kernel { tr("Hide kernel threads") } else { tr("Show kernel threads") };
        footer = footer.push(label("\u{b7}", palette.fg_dim)).push(link(
            title,
            Message::HealthRevealToggled(Reveal::KernelThreads),
            palette,
        ));
    }
    let body = column![
        top,
        container(head).padding([0.0, SM]),
        hairline_across(palette),
        scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill),
        hairline_across(palette),
        footer,
    ]
    .spacing(SM);
    let face = super::server_header::card_face(palette);
    container(body).padding(MD).width(Length::Fill).height(Length::Fill).style(move |_| face).into()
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
        warn: palette.fg_dim,
        info: palette.fg_dim,
        ok: palette.fg_dim,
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
        let state = app.health();
        let mut left = column![].spacing(MD);
        if let Some(disks) = disks_card(snapshot, state, &summary_palette) {
            left = left.push(disks);
        }
        if let Some(interfaces) = interfaces_card(snapshot, state, &summary_palette) {
            left = left.push(interfaces);
        }
        left = left.push(glance_card(app, &summary_palette));
        let processes = processes_card(app, snapshot, failing, &palette);
        if stacks_summary(size.width) {
            let page = column![left, container(processes).height(Length::Fixed(480.0))].spacing(MD);
            scrollable(container(page).padding(MD)).style(super::scroll::style(&palette)).into()
        } else {
            let left = scrollable(left).style(super::scroll::style(&palette)).width(SUMMARY_WIDTH);
            row![left, processes].spacing(MD).height(Length::Fill).into()
        }
    });
    let mut top = column![].spacing(MD);
    if let Some(strip) = warning_strip(app, snapshot, &summary_palette) {
        top = top.push(strip);
    }
    top = top.push(cards(snapshot, &app.health().history, &summary_palette));
    let body = column![top, container(columns).height(Length::Fill)].spacing(MD);
    page.push(container(body).padding(MD).width(Length::Fill).height(Length::Fill)).into()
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

pub fn live_choices(app: &App) -> Vec<(String, Message, bool)> {
    let setting = crate::refresh::setting(&app.gui_settings().refresh, porthmos_core::RefreshTab::Health);
    let mut choices = vec![(tr("Off"), Message::HealthLiveChosen(None), !setting.auto)];
    for seconds in LIVE_SECONDS {
        let title = i18n::text_with("gui.health.live_seconds", &[("seconds", &seconds.to_string())]);
        choices.push((
            title,
            Message::HealthLiveChosen(Some(seconds)),
            setting.auto && setting.interval_seconds == seconds,
        ));
    }
    choices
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
    controls.push(label(tr("Live"), palette.fg_dim).into());
    controls.push(hinted(
        segmented(live_choices(app), palette),
        i18n::text("gui.health.live_hint"),
        iced::widget::tooltip::Position::Bottom,
        palette,
    ));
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

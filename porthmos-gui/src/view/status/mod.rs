use crate::view::spacing::{TIGHT, XXS};
use iced::widget::{container, row, tooltip};
use iced::{Element, Length, alignment};
use porthmos_core::Severity;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::transfer::limit::speed_limit_note;

use super::button::{compact_button, flat, hinted, icon_button, with_keys};
use super::file_list::PADDING;
use super::text_fit::fit;
use super::{filled, format, label};
use crate::app::{App, Message, PanelSide};
use crate::geometry::{STATUS_BAR_HEIGHT, STATUS_HEIGHT};
use crate::icons::Icon;
use crate::panel::Panel;
use crate::shortcuts::Action;
use crate::update_view::badge_text;

const SEGMENT_GAP: f32 = 14.0;
const SEPARATOR: &str = "  ·  ";
const WAITING_NAME_CELLS: usize = 60;
const HINTS_MIN_WIDTH: f32 = 1200.0;
const FOOTER_ICON: f32 = 14.0;
const FOOTER_BUTTON: f32 = 20.0;
const TOGGLE_ICON: f32 = 15.0;
const TOGGLE_BUTTON: f32 = 24.0;

pub fn panel_summary(panel: &Panel) -> String {
    let (matched, shown) = panel.match_count();
    let count = match panel.filter() {
        Some(filter) => i18n::text_with(
            "gui.status.match_count",
            &[("matched", &matched.to_string()), ("shown", &shown.to_string()), ("filter", filter)],
        ),
        None => i18n::plural("list.items", shown),
    };
    let free =
        panel.free_bytes().map(|bytes| i18n::text_with("gui.status.free", &[("size", &format::size(bytes, false))]));
    let hidden = panel.show_hidden().then(|| i18n::text("gui.status.hidden_shown"));
    [Some(count), hidden, free].into_iter().flatten().collect::<Vec<_>>().join(SEPARATOR)
}

pub fn selection_text(panel: &Panel) -> Option<String> {
    let count = panel.selection_count();
    if count == 0 {
        return None;
    }
    let files: Vec<u64> = panel.selected().iter().filter(|entry| !entry.is_dir).map(|entry| entry.size).collect();
    if files.is_empty() {
        return Some(i18n::text_with("list.selected", &[("count", &count.to_string())]));
    }
    let total: u64 = files.iter().sum();
    let size = format::size(total, false);
    Some(format!("{}{SEPARATOR}{size}", i18n::text_with("list.selected", &[("count", &count.to_string())])))
}

pub fn connection_text(app: &App) -> (bool, String) {
    match app.sessions().names().into_iter().find(|tab| tab.active) {
        Some(tab) if tab.healthy => (true, i18n::text_with("gui.status.connected", &[("name", &tab.name)])),
        Some(tab) => (false, i18n::text_with("gui.status.disconnected", &[("name", &tab.name)])),
        None => (false, tr("No connection")),
    }
}

pub fn footer_actions(panel: &Panel, active: bool) -> Vec<Action> {
    let count = panel.selection_count();
    if !active || count == 0 {
        return Vec::new();
    }
    let mut actions = vec![Action::Copy, Action::Move];
    if count == 1 {
        actions.push(Action::Rename);
    }
    actions.push(Action::Delete);
    actions
}

fn footer_button<'a>(app: &'a App, side: PanelSide, action: Action) -> Element<'a, Message> {
    let state = app.action_state_of(side);
    let (icon, enabled) = match action {
        Action::Copy => (Icon::Copy, state.copy),
        Action::Move => (Icon::Move, state.move_),
        Action::Rename => (Icon::Rename, state.rename),
        _ => (Icon::Delete, state.delete),
    };
    let title = match (action, side) {
        (Action::Copy, PanelSide::Local) => tr("Copy to remote"),
        (Action::Copy, PanelSide::Remote) => tr("Copy to local"),
        (Action::Move, _) => tr("Move"),
        (Action::Rename, _) => tr("Rename"),
        _ => tr("Delete"),
    };
    let press = enabled.then_some(Message::ActionRequested(action));
    let button = icon_button(icon, FOOTER_ICON, FOOTER_BUTTON, false, press, app.palette());
    hinted(button, with_keys(app.shortcuts(), title, action), tooltip::Position::Top, app.palette())
}

pub fn panel_line<'a>(app: &'a App, side: PanelSide, panel: &Panel, cells: usize) -> Element<'a, Message> {
    let palette = app.palette();
    let mut summary = panel_summary(panel);
    if app.filter_editing_side() == Some(side) {
        summary = i18n::text_with("gui.status.filter_editing", &[("text", panel.filter().unwrap_or(""))]);
    }
    let mut line = row![container(label(fit(&summary, cells), palette.fg_dim)).width(Length::Fill).clip(true)]
        .spacing(XXS)
        .align_y(alignment::Vertical::Center);
    let actions = footer_actions(panel, app.active_side() == side);
    if !actions.is_empty() {
        line = line.push(label(selection_text(panel).unwrap_or_default(), palette.accent));
    }
    for action in actions {
        line = line.push(footer_button(app, side, action));
    }
    container(line)
        .padding([0.0, PADDING])
        .width(Length::Fill)
        .height(Length::Fixed(STATUS_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(palette.bg))
        .into()
}

pub fn hints_visible(window_width: f32) -> bool {
    window_width >= HINTS_MIN_WIDTH
}

pub fn badge_label(app: &App) -> Option<String> {
    app.update_badge().map(|badge| badge_text(&badge, app.window_size().width))
}

pub fn protocol_text(app: &App) -> Option<String> {
    let tab = app.sessions().names().into_iter().find(|tab| tab.active)?;
    let entry = app.manager().entries().iter().find(|entry| entry.name == tab.name)?;
    Some(app.protocol_name(&entry.protocol))
}

pub fn limit_text(app: &App) -> Option<String> {
    speed_limit_note(app.transfer_speed_limit())
}

pub fn keyring_text(waiting: bool) -> Option<String> {
    waiting.then(|| i18n::text("gui.status.keyring_waiting"))
}

pub fn notice_text(severity: Severity, message: &str) -> String {
    match severity {
        Severity::Error => i18n::text_with("gui.status.error", &[("message", message)]),
        Severity::Warning => i18n::text_with("gui.status.warning", &[("message", message)]),
        Severity::Info => message.to_string(),
    }
}

fn notice(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let notice = app.notices().last();
    let content = match (app.connecting(), notice) {
        _ if app.is_closing() => label(tr("Closing…"), palette.fg_muted),
        (Some(name), _) => label(i18n::text_with("gui.status.connecting", &[("name", name)]), palette.fg_muted),
        (None, Some(notice)) => {
            let color = match notice.severity {
                Severity::Error => palette.err,
                Severity::Warning => palette.fg_bright,
                Severity::Info => palette.fg_muted,
            };
            label(one_line(&notice_text(notice.severity, &notice.message.one_line())), color)
        }
        (None, None) => label(tr("Ready"), palette.fg_dim),
    };
    match (app.connecting(), notice) {
        (None, Some(notice)) if !app.is_closing() => hinted(
            content.into(),
            notice_text(notice.severity, &notice.message.to_string()),
            tooltip::Position::Top,
            palette,
        ),
        _ => content.into(),
    }
}

fn toggle<'a>(
    app: &'a App, icon: Icon, title: &str, action: Action, shown: bool, press: Message,
) -> Element<'a, Message> {
    let button = icon_button(icon, TOGGLE_ICON, TOGGLE_BUTTON, shown, Some(press), app.palette());
    let hint = with_keys(app.shortcuts(), tr(title), action);
    hinted(button, hint, tooltip::Position::Top, app.palette())
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let (connected, text) = connection_text(app);
    let (dot, color) = if connected { ("\u{25cf}", palette.ok) } else { ("\u{25cb}", palette.fg_dim) };
    let mut left =
        row![super::dot(dot, color), label(text, palette.fg_muted)].spacing(TIGHT).align_y(alignment::Vertical::Center);
    if let Some(protocol) = protocol_text(app) {
        left = left.push(label(protocol, palette.fg_dim));
    }
    let mut line = row![left].spacing(SEGMENT_GAP).align_y(alignment::Vertical::Center);
    if let Some(summary) = app.transfer_summary() {
        let press = Message::ActionRequested(Action::ToggleQueue);
        let summary = iced::widget::button(label(summary, palette.accent))
            .padding([XXS, TIGHT])
            .on_press(press)
            .style(flat(palette, palette.accent, true));
        line = line.push(summary);
    }
    line = line.push(container(notice(app)).width(Length::Fill).clip(true));
    let active_panel = match app.active_side() {
        PanelSide::Local => Some(&app.local().panel),
        PanelSide::Remote => app.right_panel(),
    };
    if let Some(text) = active_panel.and_then(selection_text) {
        line = line.push(label(text, palette.accent));
    }
    if let Some(text) = limit_text(app) {
        line = line.push(label(text, palette.accent));
    }
    if let Some(text) = keyring_text(app.keyring_waiting()) {
        line = line.push(label(text, palette.accent));
    }
    if let Some(text) = badge_label(app) {
        let tip = app.update_announcement().unwrap_or_default();
        let badge = compact_button(&text, Some(Message::UpdateBadgePressed), palette);
        line = line.push(hinted(badge, tip, tooltip::Position::Top, palette));
    }
    if hints_visible(app.window_size().width) {
        let keys = |action| app.shortcuts().label_for(action).unwrap_or_default();
        let hints = i18n::text_with(
            "gui.status.hints",
            &[("palette", &keys(Action::Palette)), ("search", &keys(Action::Search))],
        );
        line = line.push(label(hints, palette.fg_dim));
    }
    let toggles = row![
        toggle(
            app,
            Icon::SidePanel,
            "Show or hide the side panel",
            Action::ToggleSide,
            app.side_wanted(),
            Message::SideToggled
        ),
        toggle(
            app,
            Icon::BottomPanel,
            "Show or hide the bottom panel",
            Action::TerminalToggle,
            app.drawer().open,
            Message::BottomToggled
        ),
        agent_button(app),
    ]
    .spacing(XXS)
    .align_y(alignment::Vertical::Center);
    container(line.push(toggles))
        .padding([0.0, PADDING])
        .width(Length::Fill)
        .height(Length::Fixed(STATUS_BAR_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(palette.window))
        .into()
}

pub fn agent_texts(waiting: usize, names: &[String], hint: String) -> (String, String) {
    if waiting == 0 {
        return (tr("Agent"), hint);
    }
    let names = fit(&names.join(", "), WAITING_NAME_CELLS);
    let caption = i18n::text_with("gui.agent.waiting", &[("count", &waiting.to_string())]);
    (caption, format!("{} · {hint}", i18n::text_with("gui.agent.waiting_hint", &[("names", &names)])))
}

fn agent_button(app: &App) -> Element<'_, Message> {
    let hint = with_keys(app.shortcuts(), tr("Show or hide the agent"), Action::ToggleAgent);
    let (waiting, names) = app.agent_conversations().waiting();
    let (caption, hint) = agent_texts(waiting, &names, hint);
    let button = if waiting == 0 {
        let press = Some(Message::AgentToggled);
        icon_button(Icon::AgentPanel, TOGGLE_ICON, TOGGLE_BUTTON, app.agent_open(), press, app.palette())
    } else {
        compact_button(&caption, Some(Message::AgentToggled), app.palette())
    };
    hinted(button, hint, tooltip::Position::Top, app.palette())
}

fn one_line(message: &str) -> String {
    super::text_fit::fit(message, 400)
}

#[cfg(test)]
mod tests;

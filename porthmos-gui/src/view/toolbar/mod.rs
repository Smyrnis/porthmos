use iced::widget::{button, column, container, mouse_area, row, space, stack};
use iced::{Element, Length, alignment};
use porthmos_core::i18n::label as tr;

use super::button::{Look, flat, tool_button, with_keys};
use super::spacing::{MD, SM, TIGHT, XS, XXS};
use super::{filled, floating, label};
use crate::app::{App, Message, PanelSide};
use crate::geometry::TOOLBAR_HEIGHT;
use crate::icons::Icon;
use crate::menus::{MoreItem, MoreState, more_items};
use crate::shortcuts::{Action, Shortcuts};

const MORE_MENU_WIDTH: f32 = 260.0;
const MORE_RIGHT_INSET: f32 = 8.0;
const DIVIDER_HEIGHT: f32 = 20.0;
const LABELS_FROM: f32 = 900.0;

pub fn shows_labels(width: f32) -> bool {
    width >= LABELS_FROM
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let side = app.active_side();
    let state = app.action_state_of(side);
    let labels = shows_labels(app.frame().workspace.width);
    let connected = app.right_panel().is_some();
    let navigation = |icon: Icon, title: &str, enabled: bool, message: Message| {
        tool_button(Some(icon), title, false, title.to_string(), enabled.then_some(message), Look::Normal, palette)
    };
    let tool = |icon: Icon, title: &str, shown: bool, action: Action, enabled: bool, look: Look| {
        let hint = with_keys(app.shortcuts(), tr(title), action);
        let press = enabled.then_some(Message::PanelActionPressed(side, action));
        tool_button(Some(icon), &tr(title), shown, hint, press, look, palette)
    };
    let plain = |icon: Icon, title: &str, action: Action, enabled: bool| {
        tool(icon, title, false, action, enabled, Look::Normal)
    };
    let named = |icon: Icon, title: &str, action: Action, enabled: bool| {
        tool(icon, title, labels, action, enabled, Look::Normal)
    };
    let divider = || {
        let line = container(space()).width(Length::Fixed(1.0)).height(Length::Fixed(DIVIDER_HEIGHT));
        line.style(filled(palette.line))
    };
    let (terminal, terminal_enabled, terminal_hint) = match side {
        PanelSide::Local => (Icon::Terminal, state.local_terminal, tr("Open a terminal in this computer's folder")),
        PanelSide::Remote if state.remote_terminal => {
            (Icon::RemoteTerminal, true, tr("Open a terminal on the connection"))
        }
        PanelSide::Remote => (Icon::RemoteTerminal, false, tr("Needs a connection that supports a terminal")),
    };
    let terminal = tool_button(
        Some(terminal),
        "",
        false,
        terminal_hint,
        terminal_enabled.then_some(Message::TerminalRequested(side)),
        Look::Normal,
        palette,
    );
    let panes = if app.shown_side().is_none() { Look::Chosen } else { Look::Normal };
    let more = tool_button(
        Some(Icon::More),
        &tr("More"),
        false,
        tr("More"),
        Some(Message::MoreMenuToggled),
        if app.more_open() { Look::Chosen } else { Look::Normal },
        palette,
    );
    let line = row![
        navigation(Icon::Back, &tr("Back"), app.can_go_back(side), Message::NavigateBack(side)),
        navigation(Icon::Forward, &tr("Forward"), app.can_go_forward(side), Message::NavigateForward(side)),
        navigation(Icon::Up, &tr("Up"), app.can_go_up(side), Message::NavigateUp(side)),
        divider(),
        named(Icon::NewFolder, "New folder", Action::NewFolder, state.new_folder),
        named(Icon::Upload, "Upload", Action::Copy, connected && side == PanelSide::Local),
        named(Icon::Import, "Download", Action::Copy, connected && side == PanelSide::Remote),
        named(Icon::Sync, "Sync", Action::Sync, app.sync_possible()),
        space().width(Length::Fill),
        plain(Icon::Search, "Search", Action::Search, true),
        plain(Icon::Filter, "Filter", Action::StartFilter, true),
        plain(Icon::Refresh, "Refresh", Action::Refresh, state.refresh),
        plain(Icon::Bookmark, "Bookmarks\u{2026}", Action::Bookmarks, true),
        terminal,
        divider(),
        tool(Icon::TwoPanes, "Show one or two panes", false, Action::TwoPanes, connected, panes),
        more,
    ]
    .spacing(XXS)
    .align_y(alignment::Vertical::Center);
    container(line)
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(TOOLBAR_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(palette.bg))
        .into()
}

pub fn more_keys(shortcuts: &Shortcuts, item: MoreItem) -> Option<String> {
    item.action().and_then(|action| shortcuts.label_for(action))
}

pub fn more_menu(app: &App) -> Element<'_, Message> {
    let palette = *app.palette();
    let mut items = column![];
    for (item, title, enabled) in more_items(MoreState {
        hidden_shown: app.hidden_shown(),
        file: app.single_file(),
        sync: app.sync_possible(),
        reopen: !app.reopen_offer().is_empty(),
        files: app.workspace().shows_files(),
    }) {
        let color = if enabled { palette.fg_bright } else { palette.fg_dim };
        let mut line = row![label(title, color), space().width(Length::Fill)].spacing(MD);
        if let Some(keys) = more_keys(app.shortcuts(), item) {
            line = line.push(label(keys, palette.fg_dim));
        }
        let row_button = button(line)
            .padding([TIGHT, MD])
            .width(Length::Fixed(MORE_MENU_WIDTH))
            .on_press_maybe(enabled.then_some(Message::MoreItemChosen(item)))
            .style(flat(&palette, color, enabled));
        items = items.push(row_button);
    }
    let panel = container(items).padding(XS).style(floating(&palette));
    let backdrop =
        mouse_area(container(space()).width(Length::Fill).height(Length::Fill)).on_press(Message::MoreMenuToggled);
    let workspace = app.frame().workspace;
    let right = app.window_size().width - (workspace.x + workspace.width) + MORE_RIGHT_INSET;
    let placed = container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding { top: workspace.y + TOOLBAR_HEIGHT, right: right.max(0.0), ..iced::Padding::ZERO })
        .align_x(alignment::Horizontal::Right)
        .align_y(alignment::Vertical::Top);
    stack![backdrop, placed].into()
}

#[cfg(test)]
mod tests;

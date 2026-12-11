use iced::widget::{column, container, mouse_area, row, scrollable, space, stack, text_input};
use iced::{Color, Element, Length, alignment, mouse};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{EnvironmentTier, TerminalId};
use porthmos_ui::SANS;

use super::button::{close_button, compact_button, hinted, icon_button, with_keys};
use super::terminal_grid::terminal_grid;
use super::text_fit::fit;
use super::{bold_label, filled, floating, hairline_across, label};
use crate::app::{App, Message};
use crate::drawer::layout::{Direction, Layout};
use crate::drawer::links::Link;
use crate::drawer::search::search_status;
use crate::drawer::{Drawer, DrawerView, ServerMark, TerminalPane, TerminalSource, TerminalTab};
use crate::geometry::{DRAWER_HEADER_HEIGHT, ROW_HEIGHT};
use crate::icons::Icon;
use crate::shortcuts::Action;
use crate::theme::{Palette, server_color};
use crate::view::spacing::{MD, SM, XS};

const EDGE_WIDTH: f32 = 2.0;
pub const RING_WIDTH: f32 = 2.0;
const TITLE_CELLS: usize = 24;
const WHEEL_LINE: f32 = 60.0;
const TARGET_CELLS: usize = 64;
const SEARCH_WIDTH: f32 = 320.0;
const SEARCH_HEIGHT: f32 = 32.0;
const SEARCH_INPUT_WIDTH: f32 = 160.0;
const SEARCH_STATUS_CELLS: usize = 12;

const ACTION_ICON: f32 = 14.0;
const ACTION_BUTTON: f32 = 22.0;
const BANNER_TINT: f32 = 0.14;
const BANNER_EDGE: f32 = 2.0;
const BANNER_NAME_CELLS: usize = 40;

pub fn tab_title(title: &str) -> String {
    if title.is_empty() { tr("Terminal") } else { title.to_string() }
}

pub fn search_bar(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let search = app.drawer().search();
    let input = text_input(&tr("Search in terminal"), &search.query)
        .id(App::terminal_search_id())
        .on_input(Message::TerminalSearchTyped)
        .on_submit(Message::TerminalSearchSubmitted)
        .style(crate::view::input::style(palette))
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fixed(SEARCH_INPUT_WIDTH));
    let status =
        search_status(search.missed, &search.query).map(|text| label(fit(&text, SEARCH_STATUS_CELLS), palette.err));
    let previous = hinted(
        compact_button("↑", Some(Message::TerminalSearchPrevious), palette),
        tr("Previous match"),
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let next = hinted(
        compact_button("↓", Some(Message::TerminalSearchNext), palette),
        tr("Next match"),
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let close = hinted(
        close_button(Message::TerminalSearchClosed, tr("Close search"), palette),
        tr("Close search"),
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let mut line = row![input].spacing(SM).align_y(alignment::Vertical::Center);
    if let Some(status) = status {
        line = line.push(status);
    }
    line = line.push(previous).push(next).push(close);
    container(line)
        .padding([0.0, SM])
        .height(Length::Fixed(SEARCH_HEIGHT))
        .max_width(SEARCH_WIDTH)
        .align_y(alignment::Vertical::Center)
        .style(floating(palette))
        .into()
}

pub fn exit_text(exited: Option<Option<u32>>) -> Option<String> {
    match exited? {
        None => Some(tr("Exited")),
        Some(status) => Some(i18n::text_with("gui.terminal.exited_with", &[("status", &status.to_string())])),
    }
}

pub fn edge_color(focused: bool, palette: &Palette) -> Color {
    if focused { palette.accent } else { palette.line_strong }
}

pub fn hint_text(key: &str) -> String {
    if key.is_empty() {
        i18n::text("gui.terminal.empty_unbound")
    } else {
        i18n::text_with("gui.terminal.empty", &[("key", key)])
    }
}

pub fn empty_hint(app: &App) -> String {
    hint_text(&app.shortcuts().label_for(Action::Terminal).unwrap_or_default())
}

pub struct TabEntry {
    pub id: TerminalId,
    pub label: String,
    pub active: bool,
}

pub fn tab_label(pane: &TerminalPane, pane_count: usize) -> String {
    let title = tab_title(&pane.title);
    let label = match exit_text(pane.exited) {
        Some(status) => format!("{title} · {status}"),
        None => title,
    };
    if pane_count > 1 { format!("{label} [{pane_count}]") } else { label }
}

pub fn ring_width(pane_count: usize) -> f32 {
    if pane_count > 1 { RING_WIDTH } else { 0.0 }
}

pub fn ring_color(focused: bool, palette: &Palette) -> Color {
    if focused { palette.accent } else { palette.line_strong }
}

pub fn tab_entries(drawer: &Drawer) -> Vec<TabEntry> {
    drawer
        .tabs
        .iter()
        .enumerate()
        .filter_map(|(index, tab)| {
            let pane = drawer.pane(tab.focus)?;
            Some(TabEntry {
                id: tab.id,
                label: tab_label(pane, tab.layout.leaves().len()),
                active: index == drawer.active,
            })
        })
        .collect()
}

pub fn tab_title_color(active: bool, drawer_focused: bool, palette: &Palette) -> Color {
    if active && drawer_focused { palette.fg_bright } else { palette.fg_muted }
}

fn tab_button<'a>(entry: TabEntry, focused: bool, palette: &Palette) -> Element<'a, Message> {
    let color = tab_title_color(entry.active, focused, palette);
    let title = fit(&entry.label, TITLE_CELLS);
    let text = if entry.active { bold_label(title, color) } else { label(title, color) };
    let underline = if entry.active { edge_color(focused, palette) } else { palette.terminal };
    let close = hinted(
        close_button(Message::TerminalTabClosed(entry.id), tr("Close terminal tab"), palette),
        tr("Close terminal tab"),
        iced::widget::tooltip::Position::Bottom,
        palette,
    );
    let body = container(row![text, close].spacing(SM).align_y(alignment::Vertical::Center)).padding([0.0, MD]);
    let tab = column![
        container(body).height(Length::Fill).align_y(alignment::Vertical::Center),
        container(space()).width(Length::Fill).height(EDGE_WIDTH).style(filled(underline)),
    ]
    .width(Length::Shrink);
    mouse_area(tab).on_press(Message::TerminalTabSelected(entry.id)).into()
}

#[cfg(test)]
pub fn strip_labels(app: &App) -> Vec<String> {
    let mut labels: Vec<String> = tab_entries(app.drawer()).into_iter().map(|entry| entry.label).collect();
    labels.extend([app.transfers_tab_label(), tr("History")]);
    labels
}

fn view_entry<'a>(title: String, active: bool, press: Message, palette: &Palette) -> Element<'a, Message> {
    let color = tab_title_color(active, true, palette);
    let title = fit(&title, TITLE_CELLS);
    let text = if active { bold_label(title, color) } else { label(title, color) };
    let underline = if active { palette.accent } else { palette.terminal };
    let tab = column![
        container(container(text).padding([0.0, MD])).height(Length::Fill).align_y(alignment::Vertical::Center),
        container(space()).width(Length::Fill).height(EDGE_WIDTH).style(filled(underline)),
    ]
    .width(Length::Shrink);
    mouse_area(tab).on_press(press).into()
}

fn view_entries<'a>(app: &App, palette: &Palette) -> iced::widget::Row<'a, Message> {
    let view = app.drawer().view;
    row![
        view_entry(app.transfers_tab_label(), view == DrawerView::Transfers, Message::TransfersViewSelected, palette),
        view_entry(tr("History"), view == DrawerView::History, Message::HistoryViewSelected, palette),
    ]
}

pub fn strip_scroll(delta: mouse::ScrollDelta) -> f32 {
    match delta {
        mouse::ScrollDelta::Lines { y, .. } => -y * WHEEL_LINE,
        mouse::ScrollDelta::Pixels { y, .. } => -y,
    }
}

pub fn tab_strip(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let focused = app.drawer().shows_focus();
    let showing = app.drawer().view == DrawerView::Terminals;
    let mut tabs = row![].align_y(alignment::Vertical::Center);
    if app.drawer().tabs.is_empty() {
        tabs = tabs.push(view_entry(tab_title(""), showing, Message::TerminalViewSelected, palette));
    }
    for mut entry in tab_entries(app.drawer()) {
        entry.active &= showing;
        tabs = tabs.push(tab_button(entry, focused, palette));
    }
    tabs = tabs.push(view_entries(app, palette));
    let hidden = scrollable::Scrollbar::new().width(0).scroller_width(0);
    let tabs = scrollable(tabs)
        .id(App::drawer_tabs_id())
        .direction(scrollable::Direction::Horizontal(hidden))
        .width(Length::Fill)
        .height(Length::Fill);
    let tabs = mouse_area(tabs).on_scroll(|delta| Message::DrawerTabsWheeled(strip_scroll(delta)));
    tabs.into()
}

fn header(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let focused = app.drawer().shows_focus();
    let edge = container(space()).width(EDGE_WIDTH).height(Length::Fill).style(filled(edge_color(focused, palette)));
    let target = hovered_link(app.drawer()).map(|link| {
        let shown = fit(&link.target, TARGET_CELLS);
        label(i18n::text_with("gui.terminal.link_target", &[("target", &shown)]), palette.fg_dim)
    });
    let mut line = row![edge, container(tab_strip(app)).width(Length::Fill).height(Length::Fill)];
    if let Some(target) = target {
        line = line.push(container(target).padding([0.0, MD]).align_y(alignment::Vertical::Center));
    }
    if let Some(mark) = header_connection(app) {
        line = line.push(connection_label(mark, palette));
    }
    line.push(header_actions(app)).align_y(alignment::Vertical::Center).height(DRAWER_HEADER_HEIGHT).into()
}

pub fn hovered_link(drawer: &Drawer) -> Option<&Link> {
    let tab = drawer.active_tab()?;
    tab.layout.leaves().into_iter().find_map(|id| drawer.pane(id)?.hover.as_ref())
}

pub fn pane_has_focus(drawer: &Drawer, tab: &TerminalTab, id: TerminalId) -> bool {
    drawer.open && drawer.focused && tab.focus == id
}

pub fn shows_banner(sources: &[TerminalSource]) -> bool {
    sources.windows(2).any(|pair| pair[0] != pair[1])
}

pub fn banner_face(production: bool, palette: &Palette) -> Color {
    if production { palette.warn.scale_alpha(BANNER_TINT) } else { palette.surface }
}

fn banner<'a>(mark: ServerMark, palette: &Palette) -> Element<'a, Message> {
    let color = mark.color.map(|color| server_color(color, palette));
    let mut line = row![].spacing(SM).align_y(alignment::Vertical::Center);
    if let Some(color) = color {
        line = line.push(super::dot("\u{25cf}", color));
    }
    line = line.push(label(fit(&mark.name, BANNER_NAME_CELLS), palette.fg_bright));
    if mark.production {
        line = line.push(super::environment::badge(EnvironmentTier::Prod, palette));
    }
    let face = banner_face(mark.production, palette);
    let text = container(line)
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(ROW_HEIGHT)
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(face));
    let edge = color.unwrap_or(palette.warn);
    column![text, container(space()).width(Length::Fill).height(BANNER_EDGE).style(filled(edge))].into()
}

fn tab_sources(drawer: &Drawer, tab: &TerminalTab) -> Vec<TerminalSource> {
    tab.layout.leaves().into_iter().filter_map(|leaf| Some(drawer.pane(leaf)?.source)).collect()
}

pub fn header_connection(app: &App) -> Option<ServerMark> {
    let drawer = app.drawer();
    let tab = drawer.active_tab().filter(|_| drawer.view == DrawerView::Terminals)?;
    let sources = tab_sources(drawer, tab);
    if shows_banner(&sources) {
        return None;
    }
    let source = *sources.first()?;
    let TerminalSource::Remote(session) = source else {
        return None;
    };
    app.server_mark(source).or_else(|| {
        let name = app.sessions().names().into_iter().find(|tab| tab.id == session)?.name;
        Some(ServerMark { name, production: false, color: None })
    })
}

fn connection_label<'a>(mark: ServerMark, palette: &Palette) -> Element<'a, Message> {
    let mut line = row![].spacing(SM).align_y(alignment::Vertical::Center);
    if let Some(color) = mark.color {
        line = line.push(super::dot("\u{25cf}", server_color(color, palette)));
    }
    line = line.push(label(fit(&mark.name, BANNER_NAME_CELLS), palette.fg_bright));
    if mark.production {
        line = line.push(super::environment::badge(EnvironmentTier::Prod, palette));
    }
    let face = if mark.production { banner_face(true, palette) } else { palette.terminal };
    container(line)
        .padding([0.0, SM])
        .height(Length::Fill)
        .align_y(alignment::Vertical::Center)
        .style(filled(face))
        .into()
}

fn header_actions<'a>(app: &'a App) -> Element<'a, Message> {
    let palette = app.palette();
    let action = |icon: Icon, title: String, press: Option<Message>| {
        let button = icon_button(icon, ACTION_ICON, ACTION_BUTTON, false, press, palette);
        hinted(button, title, iced::widget::tooltip::Position::Top, palette)
    };
    let split = app.drawer().view == DrawerView::Terminals && app.drawer().active_tab().is_some();
    let keyed = |title: &str, key: Action| with_keys(app.shortcuts(), tr(title), key);
    row![
        action(Icon::Add, keyed("New terminal tab", Action::TerminalNewTab), Some(Message::TerminalNewTab)),
        action(
            Icon::TwoPanes,
            keyed("Split terminal side by side", Action::TerminalSplitRight),
            split.then_some(Message::ActionRequested(Action::TerminalSplitRight)),
        ),
        action(
            Icon::Close,
            keyed("Show or hide the bottom panel", Action::TerminalToggle),
            Some(Message::BottomToggled)
        ),
    ]
    .spacing(XS)
    .padding([0.0, SM])
    .align_y(alignment::Vertical::Center)
    .into()
}

fn layout_view<'a>(app: &'a App, tab: &'a TerminalTab, layout: &'a Layout, count: usize) -> Element<'a, Message> {
    let drawer = app.drawer();
    let palette = app.palette();
    match layout {
        Layout::Leaf(id) => {
            let id = *id;
            let Some(pane) = drawer.pane(id) else {
                return container(space()).into();
            };
            let body: Element<Message> = match pane.snapshot() {
                Some(snapshot) => {
                    let grid = terminal_grid(
                        id,
                        snapshot,
                        palette,
                        drawer.shows_focus() && tab.focus == id,
                        move |size| Message::TerminalResized(id, size),
                        move |event| Message::TerminalPointer(id, event),
                    )
                    .link(pane.hover.as_ref().map_or_else(Vec::new, |link| link.segments.clone()));
                    if app.terminal_has_keys() && tab.focus == id {
                        grid.input_method(move |text| Message::TerminalComposed(id, text)).into()
                    } else {
                        grid.into()
                    }
                }
                None => container(space()).into(),
            };
            let body: Element<Message> = if pane.exited.is_some() {
                let notice = container(label(i18n::text("gui.terminal.ended_notice"), palette.warn))
                    .padding([0.0, SM])
                    .width(Length::Fill)
                    .height(ROW_HEIGHT)
                    .align_y(alignment::Vertical::Center)
                    .style(filled(palette.surface));
                column![body, notice].into()
            } else {
                body
            };
            let mark = app.server_mark(pane.source).filter(|_| shows_banner(&tab_sources(drawer, tab)));
            let body: Element<Message> = match mark {
                Some(mark) => column![banner(mark, palette), body].into(),
                None => body,
            };
            let width = ring_width(count);
            if width == 0.0 {
                return body;
            }
            let ring = ring_color(pane_has_focus(drawer, tab, id), palette);
            container(body).padding(width).width(Length::Fill).height(Length::Fill).style(filled(ring)).into()
        }
        Layout::Split { direction, first, second } => {
            let half = |child: &'a Layout, direction: Direction| {
                let child = layout_view(app, tab, child, count);
                match direction {
                    Direction::Right => container(child).width(Length::FillPortion(1)).height(Length::Fill),
                    Direction::Down => container(child).width(Length::Fill).height(Length::FillPortion(1)),
                }
            };
            match direction {
                Direction::Right => row![half(first, *direction), half(second, *direction)].into(),
                Direction::Down => column![half(first, *direction), half(second, *direction)].into(),
            }
        }
    }
}

pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let drawer = app.drawer();
    if !drawer.open {
        return None;
    }
    let palette = app.palette();
    let body: Element<Message> = match drawer.active_tab().filter(|_| drawer.view == DrawerView::Terminals) {
        Some(tab) => layout_view(app, tab, &tab.layout, tab.layout.leaves().len()),
        None if drawer.view == DrawerView::Transfers => super::transfer_queue::view(app),
        None if drawer.view == DrawerView::History => super::history::view(app),
        None => container(label(empty_hint(app), palette.fg_dim))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into(),
    };
    let body: Element<Message> = if drawer.search().open && drawer.view == DrawerView::Terminals {
        let bar = container(search_bar(app)).width(Length::Fill).align_x(alignment::Horizontal::Right).padding(SM);
        stack![body, bar].into()
    } else {
        body
    };
    let page = column![header(app), hairline_across(palette), body];
    Some(
        container(page)
            .width(Length::Fill)
            .height(Length::Fixed(app.drawer_px()))
            .style(filled(palette.terminal))
            .into(),
    )
}

#[cfg(test)]
mod tests;

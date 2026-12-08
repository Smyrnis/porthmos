use crate::view::spacing::{MD, TIGHT, XS, XXS};
use iced::widget::{button, column, container, mouse_area, row, space, stack, svg, tooltip};
use iced::{Alignment, Background, Border, Element, Length, alignment};
use porthmos_core::i18n::label as tr;

use super::button::{flat, hinted, icon_button};
use super::{bold_label, filled, floating, label, radius};
use crate::app::{App, Message};
use crate::geometry::TAB_HEIGHT;
use crate::icons::{self, Icon};
use crate::menus::{MoreItem, MoreState, more_items};
use crate::shortcuts::Shortcuts;
use crate::theme::{Palette, server_color};

const LOCAL_TAB_PADDING: f32 = 14.0;
const TAB_INSET: f32 = 3.0;
const MORE_MENU_WIDTH: f32 = 260.0;
const MORE_RIGHT_INSET: f32 = 36.0;
const MORE_ICON: f32 = 16.0;
const MORE_BUTTON: f32 = 26.0;
const CLOSE_SIZE: f32 = 14.0;

fn close_button<'a>(index: usize, palette: &Palette) -> Element<'a, Message> {
    button(svg(icons::handle(Icon::Close, palette.light)).width(CLOSE_SIZE).height(CLOSE_SIZE))
        .padding(XXS)
        .on_press(Message::TabClosed(index))
        .style(flat(palette, palette.fg_bright, true))
        .into()
}

pub fn tab_face(palette: &Palette, active: bool) -> container::Style {
    container::Style {
        background: active.then_some(Background::Color(palette.row_focus_inactive)),
        border: Border { radius: radius::CONTROL.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn strip(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let local_active = app.sessions().is_empty() || app.active_side() == crate::app::PanelSide::Local;
    let local_color = if local_active { palette.fg_bright } else { palette.fg_muted };
    let mut tabs =
        row![container(label(tr("Local"), local_color)).padding([TIGHT, LOCAL_TAB_PADDING])].align_y(Alignment::Center);
    for (index, tab) in app.sessions().names().into_iter().enumerate() {
        let entry = app.manager().entries().iter().find(|entry| entry.name == tab.name);
        let tier = entry.and_then(|entry| entry.tier());
        let mark = entry.and_then(|entry| entry.server_color());
        let (title, color) = match (tab.healthy, tab.active) {
            (false, _) => (format!("! {}", tab.name), palette.err),
            (true, true) => (tab.name, palette.fg_bright),
            (true, false) => (tab.name, palette.fg_muted),
        };
        let text = if tab.active { bold_label(title, color) } else { label(title, color) };
        let mut body = row![container(text).padding(iced::Padding { right: XS, left: MD, ..iced::Padding::ZERO })]
            .spacing(XXS)
            .height(Length::Fill)
            .align_y(Alignment::Center);
        if let Some(mark) = mark {
            body = body.push(super::dot("\u{25cf}", server_color(mark, palette)));
        }
        if let Some(tier) = tier {
            body = body.push(super::environment::badge(tier, palette));
        }
        let face = tab_face(palette, tab.active);
        let tab = container(body.push(close_button(index, palette)))
            .padding(iced::Padding { right: TIGHT, ..iced::Padding::ZERO })
            .height(Length::Fixed(TAB_HEIGHT - 2.0 * TAB_INSET))
            .style(move |_| face);
        tabs = tabs.push(mouse_area(tab).on_press(Message::TabClicked(index)));
    }
    let more =
        icon_button(Icon::More, MORE_ICON, MORE_BUTTON, app.more_open(), Some(Message::MoreMenuToggled), palette);
    tabs = tabs
        .push(space().width(Length::Fill))
        .push(hinted(more, tr("More"), tooltip::Position::Bottom, palette))
        .push(super::connections::button(palette));
    container(tabs)
        .width(Length::Fill)
        .height(Length::Fixed(TAB_HEIGHT))
        .align_y(iced::alignment::Vertical::Center)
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
        .padding(iced::Padding { top: workspace.y + TAB_HEIGHT, right: right.max(0.0), ..iced::Padding::ZERO })
        .align_x(alignment::Horizontal::Right)
        .align_y(alignment::Vertical::Top);
    stack![backdrop, placed].into()
}

#[cfg(test)]
mod tests;

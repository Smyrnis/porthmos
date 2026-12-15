use crate::view::radius;
use crate::view::spacing::{SM, XS};
use iced::widget::{button, container, mouse_area, pick_list, row, space, text_input};
use iced::{Background, Border, Element, Length, alignment};
use porthmos_core::edit::printable;
use porthmos_core::i18n::label as tr;
use porthmos_ui::elevation::{Level, floating};

use super::button::{close_button, flat};
use super::text_fit::fit;
use super::{bold_label, filled, label};
use crate::app::{App, Message, PanelSide};
use crate::breadcrumbs::{Crumb, crumbs};
use crate::geometry::{HAIRLINE, PANE_HEADER_HEIGHT, ROW_HEIGHT, TOOLBAR_HEIGHT};
use crate::panel::Panel;
use crate::theme::server_color;
use porthmos_ui::SANS_SEMIBOLD;

const CRUMB_PADDING: usize = 3;
const CHAR_WIDTH: f32 = 7.5;
const SWITCH_WIDTH: f32 = 168.0;
const FIELD_HEIGHT: f32 = 24.0;
const FOCUS_LINE: f32 = 2.0;
const HEADER_TAKEN: f32 = 280.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub connection: Option<usize>,
    pub name: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&fit(&self.name, SWITCH_CELLS))
    }
}

const SWITCH_CELLS: usize = 18;

pub fn choices(app: &App, side: PanelSide) -> (Vec<Choice>, Option<Choice>) {
    let computer = Choice { connection: None, name: tr("This computer") };
    let one = app.shown_side().is_some();
    if side == PanelSide::Local && !one {
        return (vec![computer.clone()], Some(computer));
    }
    let tabs = app.sessions().names();
    let open = tabs.iter().enumerate().map(|(index, tab)| {
        let name = if tab.healthy { tab.name.clone() } else { format!("! {}", tab.name) };
        (Choice { connection: Some(index), name }, tab.active)
    });
    let open: Vec<(Choice, bool)> = open.collect();
    let chosen = match side {
        PanelSide::Local => Some(computer.clone()),
        PanelSide::Remote => open.iter().find(|(_, active)| *active).map(|(choice, _)| choice.clone()),
    };
    let mut all: Vec<Choice> = open.into_iter().map(|(choice, _)| choice).collect();
    if one {
        all.insert(0, computer);
    }
    (all, chosen)
}

fn switch<'a>(app: &'a App, side: PanelSide) -> Element<'a, Message> {
    let palette = app.palette();
    let (all, chosen) = choices(app, side);
    if all.len() < 2 {
        let name = chosen.map(|choice| choice.to_string()).unwrap_or_default();
        return container(bold_label(name, palette.fg_bright)).padding([0.0, SM]).into();
    }
    pick_list(all, chosen, |choice| match choice.connection {
        Some(index) => Message::TabClicked(index),
        None => Message::ComputerChosen,
    })
    .style(super::dropdown::style(palette))
    .menu_style(super::dropdown::menu_style(palette))
    .text_size(porthmos_ui::text::BODY)
    .font(SANS_SEMIBOLD)
    .padding([XS, SM])
    .width(Length::Fixed(SWITCH_WIDTH))
    .into()
}

fn marks<'a>(app: &'a App) -> (Vec<Element<'a, Message>>, Option<usize>) {
    let palette = app.palette();
    let Some((index, tab)) = app.sessions().names().into_iter().enumerate().find(|(_, tab)| tab.active) else {
        return (Vec::new(), None);
    };
    let entry = app.manager().entries().iter().find(|entry| entry.name == tab.name);
    let mut marks = Vec::new();
    if let Some(mark) = entry.and_then(|entry| entry.server_color()) {
        marks.push(super::dot("\u{25cf}", server_color(mark, palette)));
    }
    if let Some(tier) = entry.and_then(|entry| entry.tier()) {
        marks.push(super::environment::badge(tier, palette));
    }
    (marks, Some(index))
}

pub fn visible_crumbs(all: &[Crumb], max_chars: usize) -> (bool, &[Crumb]) {
    let mut used = 0;
    let mut first = all.len();
    for (index, crumb) in all.iter().enumerate().rev() {
        used += crumb.label.chars().count() + CRUMB_PADDING;
        if used > max_chars && index + 1 != all.len() {
            break;
        }
        first = index;
    }
    (first > 0, &all[first..])
}

fn crumb_strip<'a>(app: &'a App, side: PanelSide, panel: &Panel, width: f32) -> Element<'a, Message> {
    let palette = *app.palette();
    let all = crumbs(panel.path());
    let room = ((width - HEADER_TAKEN).max(0.0) / CHAR_WIDTH) as usize;
    let (clipped, shown) = visible_crumbs(&all, room);
    let last = shown.len().saturating_sub(1);
    let mut strip = row![].spacing(XS).align_y(alignment::Vertical::Center);
    if clipped {
        strip = strip.push(label("…", palette.fg_dim));
    }
    for (index, crumb) in shown.iter().enumerate() {
        let current = index == last;
        let title = if current {
            bold_label(printable(&crumb.label), palette.fg_bright)
        } else {
            label(printable(&crumb.label), palette.fg_muted)
        };
        let target = crumb.path.clone();
        let item = button(title)
            .padding([XS, XS])
            .on_press(Message::CrumbPressed(side, target))
            .style(flat(&palette, palette.fg, true));
        strip = strip.push(item);
        if !current {
            strip = strip.push(label("›", palette.fg_dim));
        }
    }
    let rest = mouse_area(space().width(Length::Fill).height(Length::Fill)).on_press(Message::PathEditStarted(side));
    let line = row![strip, rest].align_y(alignment::Vertical::Center).height(Length::Fill);
    field_frame(line.into(), &palette, false)
}

fn frame_border(editing: bool, palette: &crate::theme::Palette) -> Border {
    if editing {
        Border { color: palette.accent, width: 1.5, radius: radius::CONTROL.into() }
    } else {
        Border { color: palette.line_strong, width: 1.0, radius: radius::CONTROL.into() }
    }
}

fn field_frame<'a>(
    content: Element<'a, Message>, palette: &crate::theme::Palette, editing: bool,
) -> Element<'a, Message> {
    let border = frame_border(editing, palette);
    let fill = palette.surface;
    container(content)
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(FIELD_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(fill)),
            border,
            ..container::Style::default()
        })
        .into()
}

pub fn bar<'a>(app: &'a App, side: PanelSide, panel: &'a Panel, width: f32) -> Element<'a, Message> {
    let palette = app.palette();
    let field: Element<'a, Message> = match app.path_edit().filter(|edit| edit.side == side) {
        Some(edit) => {
            let input = text_input("", &edit.text)
                .id(side.path_input_id())
                .on_input(Message::PathTyped)
                .on_submit(Message::PathSubmitted)
                .size(porthmos_ui::text::BODY)
                .style(super::input::bare_style(palette));
            field_frame(input.into(), palette, true)
        }
        None => crumb_strip(app, side, panel, width),
    };
    let mut line = row![switch(app, side)].spacing(XS).align_y(alignment::Vertical::Center);
    let (marks, connection) = match side {
        PanelSide::Local => (Vec::new(), None),
        PanelSide::Remote => marks(app),
    };
    for mark in marks {
        line = line.push(mark);
    }
    line = line.push(field);
    if let Some(index) = connection {
        let close = close_button(Message::TabClosed(index), tr("Close the connection"), palette);
        line = line.push(close);
    }
    let focused = app.active_side() == side && app.shown_side().is_none();
    let top = if focused { palette.accent } else { palette.bg };
    let top = container(space()).width(Length::Fill).height(Length::Fixed(FOCUS_LINE)).style(filled(top));
    let body = container(line).padding([0.0, SM]).height(Length::Fill).align_y(alignment::Vertical::Center);
    container(iced::widget::column![top, body])
        .width(Length::Fill)
        .height(Length::Fixed(PANE_HEADER_HEIGHT))
        .style(filled(palette.bg))
        .into()
}

pub fn more_text(more: usize) -> Option<String> {
    (more > 0).then(|| porthmos_core::i18n::text_with("common.and_more", &[("count", &more.to_string())]))
}

const CANDIDATE_INSET: f32 = SWITCH_WIDTH + 12.0;
const CANDIDATE_MIN_WIDTH: f32 = 180.0;
const CANDIDATE_CHAR_WIDTH: f32 = 8.0;
const CANDIDATE_PADDING: f32 = 16.0;

fn panel_left(app: &App, side: PanelSide) -> f32 {
    let workspace = app.frame().workspace;
    match side {
        PanelSide::Remote if app.shown_side().is_none() => workspace.x + (workspace.width - HAIRLINE) / 2.0 + HAIRLINE,
        _ => workspace.x,
    }
}

pub fn candidates(app: &App) -> Option<Element<'_, Message>> {
    let edit = app.path_edit()?;
    let listing = edit.listing.as_ref()?;
    let palette = app.palette();
    let (shown, more) = listing.shown();
    let widest = shown.iter().map(|name| name.chars().count()).max().unwrap_or(0);
    let width = (widest as f32 * CANDIDATE_CHAR_WIDTH + CANDIDATE_PADDING).max(CANDIDATE_MIN_WIDTH);
    let mut rows = iced::widget::column![];
    for name in shown {
        let entry = button(label(printable(name), palette.fg))
            .on_press(Message::PathCandidateChosen(name.clone()))
            .padding([0.0, SM])
            .height(Length::Fixed(ROW_HEIGHT))
            .width(Length::Fill)
            .style(flat(palette, palette.fg, true));
        rows = rows.push(entry);
    }
    if let Some(text) = more_text(more) {
        rows = rows.push(container(label(text, palette.fg_dim)).padding([0.0, SM]).height(Length::Fixed(ROW_HEIGHT)));
    }
    let frame = floating(Level::Elevated, radius::FLOATING, palette);
    let boxed = container(rows).width(Length::Fixed(width)).padding(XS).style(move |_| frame);
    let top = app.frame().workspace.y + TOOLBAR_HEIGHT + HAIRLINE + PANE_HEADER_HEIGHT + HAIRLINE;
    let left = panel_left(app, edit.side) + CANDIDATE_INSET;
    Some(
        container(boxed)
            .padding(iced::Padding { top, left, ..iced::Padding::ZERO })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

#[cfg(test)]
mod tests;

use crate::view::radius;
use crate::view::spacing::{SM, TIGHT, XS, XXS};
use iced::widget::{button, container, mouse_area, row, space, text_input, tooltip};
use iced::{Background, Border, Element, Length, alignment};
use porthmos_core::i18n::label as tr;

use super::button::{Look, flat, hinted, icon_button, tool_button, with_keys};
use super::{bold_label, filled, label};
use crate::app::{App, Message, PanelSide};
use crate::breadcrumbs::{Crumb, crumbs};
use crate::geometry::{HAIRLINE, PATH_BAR_HEIGHT, ROW_HEIGHT, TAB_HEIGHT};
use crate::icons::Icon;
use crate::panel::Panel;
use crate::shortcuts::Action;

const CRUMB_PADDING: usize = 3;
const CHAR_WIDTH: f32 = 7.5;
const CONTROLS_WIDTH: f32 = 150.0;
const ACTIONS_WIDTH: f32 = 112.0;
const ACTIONS_MIN_PANEL: f32 = 300.0;
const ACTION_ICON: f32 = 14.0;
const ACTION_BUTTON: f32 = 24.0;

pub fn shows_actions(panel_width: f32) -> bool {
    panel_width >= ACTIONS_MIN_PANEL
}

fn actions<'a>(app: &'a App, side: PanelSide) -> Element<'a, Message> {
    let palette = app.palette();
    let state = app.action_state_of(side);
    let button = |icon: Icon, hint: String, press: Option<Message>| {
        let button = icon_button(icon, ACTION_ICON, ACTION_BUTTON, false, press, palette);
        hinted(button, hint, tooltip::Position::Bottom, palette)
    };
    let keyed = |icon: Icon, title: &str, action: Action, enabled: bool| {
        let press = enabled.then_some(Message::PanelActionPressed(side, action));
        button(icon, with_keys(app.shortcuts(), tr(title), action), press)
    };
    let (icon, enabled, hint) = match side {
        PanelSide::Local => (Icon::Terminal, state.local_terminal, tr("Open a terminal in this computer's folder")),
        PanelSide::Remote if state.remote_terminal => {
            (Icon::RemoteTerminal, true, tr("Open a terminal on the connection"))
        }
        PanelSide::Remote => (Icon::RemoteTerminal, false, tr("Needs a connection that supports a terminal")),
    };
    row![
        keyed(Icon::NewFolder, "New folder", Action::NewFolder, state.new_folder),
        keyed(Icon::Refresh, "Refresh", Action::Refresh, state.refresh),
        keyed(Icon::Search, "Filter", Action::StartFilter, true),
        button(icon, hint, enabled.then_some(Message::TerminalRequested(side))),
    ]
    .spacing(XXS)
    .align_y(alignment::Vertical::Center)
    .into()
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
    let taken = CONTROLS_WIDTH + if shows_actions(width) { ACTIONS_WIDTH } else { 0.0 };
    let room = ((width - taken).max(0.0) / CHAR_WIDTH) as usize;
    let (clipped, shown) = visible_crumbs(&all, room);
    let last = shown.len().saturating_sub(1);
    let mut strip = row![].spacing(XXS).align_y(alignment::Vertical::Center);
    if clipped {
        strip = strip.push(label("…", palette.fg_dim));
    }
    for (index, crumb) in shown.iter().enumerate() {
        let current = index == last;
        let title = if current {
            bold_label(crumb.label.clone(), palette.fg_bright)
        } else {
            label(crumb.label.clone(), palette.fg_muted)
        };
        let target = crumb.path.clone();
        let item = button(title)
            .padding([XXS, XS])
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
        .padding([0.0, TIGHT])
        .width(Length::Fill)
        .height(Length::Fixed(PATH_BAR_HEIGHT - 12.0))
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
    let navigation = |icon: Icon, title: &str, enabled: bool, message: Message| {
        tool_button(Some(icon), title, false, title.to_string(), enabled.then_some(message), Look::Normal, palette)
    };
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
    let mut line = row![
        navigation(Icon::Back, &tr("Back"), app.can_go_back(side), Message::NavigateBack(side)),
        navigation(Icon::Forward, &tr("Forward"), app.can_go_forward(side), Message::NavigateForward(side)),
        navigation(Icon::Up, &tr("Up"), app.can_go_up(side), Message::NavigateUp(side)),
        field,
    ]
    .spacing(XS)
    .align_y(alignment::Vertical::Center);
    if shows_actions(width) {
        line = line.push(actions(app, side));
    }
    container(line)
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(PATH_BAR_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .style(filled(palette.bg))
        .into()
}

pub fn more_text(more: usize) -> Option<String> {
    (more > 0).then(|| porthmos_core::i18n::text_with("common.and_more", &[("count", &more.to_string())]))
}

const CANDIDATE_INSET: f32 = 118.0;
const CANDIDATE_MIN_WIDTH: f32 = 180.0;
const CANDIDATE_CHAR_WIDTH: f32 = 8.0;
const CANDIDATE_PADDING: f32 = 16.0;

fn panel_left(app: &App, side: PanelSide) -> f32 {
    let workspace = app.frame().workspace;
    match side {
        PanelSide::Local => workspace.x,
        PanelSide::Remote => workspace.x + (workspace.width - HAIRLINE) / 2.0 + HAIRLINE,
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
        let entry = button(label(name.clone(), palette.fg))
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
    let border = Border { color: palette.line_strong, width: 1.0, radius: radius::CHIP.into() };
    let surface = palette.surface;
    let boxed = container(rows).width(Length::Fixed(width)).padding(XXS).style(move |_| container::Style {
        background: Some(Background::Color(surface)),
        border,
        ..container::Style::default()
    });
    let top = app.frame().workspace.y + TAB_HEIGHT + HAIRLINE + PATH_BAR_HEIGHT + HAIRLINE;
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

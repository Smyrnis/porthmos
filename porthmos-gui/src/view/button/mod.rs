use crate::view::radius;
use crate::view::spacing::{LG, SM, SNUG, TIGHT, XS};
use porthmos_ui::SANS;
use std::time::Duration;

use iced::widget::button::{self, Status};
use iced::widget::{button as button_widget, container, row, svg, text, tooltip};
use iced::{Background, Border, Color, Element, Length, Padding, alignment};

use crate::app::Message;
use crate::icons::{self, Icon};
use crate::shortcuts::{Action, Shortcuts};
use crate::theme::{Palette, mix};

const BUTTON_PADDING: f32 = 5.0;
const COMPACT_PADDING: f32 = 1.0;
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
const ICON_SIZE: f32 = 16.0;
const DISABLED_OPACITY: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Normal,
    Primary,
    Chosen,
    Disabled,
}

const NAV_ITEM_HEIGHT: f32 = 30.0;
const ROUND_SIZE: f32 = 28.0;
const HOVER_LIFT: f32 = 0.07;
const PRESS_LIFT: f32 = 0.13;
const CHOSEN_TINT: f32 = 0.22;
const CHOSEN_HOVER_TINT: f32 = 0.30;
const CHOSEN_PRESS_TINT: f32 = 0.38;

const NAV_PADDING: f32 = 12.0;

fn lifted(palette: &Palette, amount: f32) -> Color {
    mix(palette.surface, palette.fg_bright, amount)
}

fn tinted(palette: &Palette, amount: f32) -> Color {
    mix(palette.surface, palette.accent, amount)
}

pub fn face(palette: &Palette, look: Look, status: Status) -> button::Style {
    let fill = match (look, status) {
        (Look::Disabled, _) => palette.surface,
        (Look::Chosen, Status::Active | Status::Disabled) => tinted(palette, CHOSEN_TINT),
        (Look::Chosen, Status::Hovered) => tinted(palette, CHOSEN_HOVER_TINT),
        (Look::Chosen, Status::Pressed) => tinted(palette, CHOSEN_PRESS_TINT),
        (_, Status::Active | Status::Disabled) => palette.surface,
        (_, Status::Hovered) => lifted(palette, HOVER_LIFT),
        (_, Status::Pressed) => lifted(palette, PRESS_LIFT),
    };
    let (text_color, border_color) = match look {
        Look::Normal => (palette.fg_bright, palette.line_strong),
        Look::Primary => (palette.accent, palette.accent),
        Look::Chosen => (palette.fg_focus, palette.accent),
        Look::Disabled => (palette.fg_dim, palette.line),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color,
        border: Border { color: border_color, width: 1.0, radius: radius::CONTROL.into() },
        ..button::Style::default()
    }
}

fn content<'a>(icon: Option<Icon>, title: &str, show_title: bool, look: Look, light: bool) -> Element<'a, Message> {
    let mut line = row![].spacing(TIGHT).align_y(alignment::Vertical::Center);
    if let Some(icon) = icon {
        let opacity = if look == Look::Disabled { DISABLED_OPACITY } else { 1.0 };
        line = line.push(svg(icons::handle(icon, light)).width(ICON_SIZE).height(ICON_SIZE).opacity(opacity));
    }
    if show_title || icon.is_none() {
        line = line.push(text(title.to_string()).size(porthmos_ui::text::BODY).font(SANS));
    }
    line.into()
}

fn pressable<'a>(
    body: Element<'a, Message>, padding: Padding, press: Option<Message>, look: Look, palette: &Palette,
) -> Element<'a, Message> {
    let palette = *palette;
    button_widget(body)
        .padding(padding)
        .on_press_maybe(press)
        .style(move |_, status| face(&palette, look, status))
        .into()
}

pub fn nav_face(palette: &Palette, selected: bool, status: Status) -> button::Style {
    let fill = match (selected, status) {
        (true, _) => palette.row_focus,
        (false, Status::Hovered | Status::Pressed) => lifted(palette, HOVER_LIFT),
        (false, _) => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: if selected { palette.fg_focus } else { palette.fg },
        border: Border { radius: radius::CONTROL.into(), ..Border::default() },
        ..button::Style::default()
    }
}

pub fn nav_item<'a>(title: &str, selected: bool, press: Message, palette: &Palette) -> Element<'a, Message> {
    nav_row(title, selected, press, NAV_PADDING, palette)
}

pub fn nested_nav_item<'a>(title: &str, selected: bool, press: Message, palette: &Palette) -> Element<'a, Message> {
    nav_row(title, selected, press, NAV_PADDING + crate::view::spacing::LG, palette)
}

fn nav_row<'a>(title: &str, selected: bool, press: Message, indent: f32, palette: &Palette) -> Element<'a, Message> {
    let palette = *palette;
    let caption = container(text(title.to_string()).size(porthmos_ui::text::BODY).font(SANS)).center_y(Length::Fill);
    button_widget(caption)
        .padding(Padding { left: indent, right: NAV_PADDING, ..Padding::ZERO })
        .width(Length::Fill)
        .height(Length::Fixed(NAV_ITEM_HEIGHT))
        .on_press(press)
        .style(move |_, status| nav_face(&palette, selected, status))
        .into()
}

pub fn flat(
    palette: &Palette, text_color: Color, hoverable: bool,
) -> impl Fn(&iced::Theme, Status) -> button::Style + use<> {
    let hover_fill = lifted(palette, HOVER_LIFT);
    move |_, status| {
        let hovered = hoverable && matches!(status, Status::Hovered | Status::Pressed);
        let fill = if hovered { hover_fill } else { Color::TRANSPARENT };
        button::Style {
            background: Some(Background::Color(fill)),
            text_color,
            border: Border { radius: radius::CHIP.into(), ..Border::default() },
            ..button::Style::default()
        }
    }
}

pub fn with_keys(shortcuts: &Shortcuts, title: String, action: Action) -> String {
    match shortcuts.label_for(action) {
        Some(keys) => format!("{title} ({keys})"),
        None => title,
    }
}

pub fn icon_button<'a>(
    icon: Icon, icon_size: f32, size: f32, selected: bool, press: Option<Message>, palette: &Palette,
) -> Element<'a, Message> {
    let palette = *palette;
    let opacity = if press.is_some() { 1.0 } else { DISABLED_OPACITY };
    let mark = svg(icons::handle(icon, palette.light)).width(icon_size).height(icon_size).opacity(opacity);
    button_widget(container(mark).center(Length::Fixed(size)))
        .padding(0)
        .on_press_maybe(press)
        .style(move |_, status| nav_face(&palette, selected, status))
        .into()
}

pub fn hinted_if<'a>(
    body: Element<'a, Message>, hint: Option<String>, position: tooltip::Position, palette: &Palette,
) -> Element<'a, Message> {
    match hint {
        Some(hint) => hinted(body, hint, position, palette),
        None => body,
    }
}

pub fn tool_button<'a>(
    icon: Option<Icon>, title: &str, show_title: bool, hint: String, press: Option<Message>, look: Look,
    palette: &Palette,
) -> Element<'a, Message> {
    let look = if press.is_none() { Look::Disabled } else { look };
    let padding = if show_title || icon.is_none() {
        Padding::from([BUTTON_PADDING, SNUG])
    } else {
        Padding::from([BUTTON_PADDING, SM])
    };
    let body = content(icon, title, show_title, look, palette.light);
    let button = pressable(body, padding, press, look, palette);
    hinted(button, hint, tooltip::Position::Bottom, palette)
}

pub fn hinted<'a>(
    body: Element<'a, Message>, hint: String, position: tooltip::Position, palette: &Palette,
) -> Element<'a, Message> {
    let surface = palette.surface;
    let border = Border { color: palette.line_strong, width: 1.0, radius: radius::CHIP.into() };
    let tip = container(text(hint).size(porthmos_ui::text::SMALL).color(palette.fg_bright)).padding([XS, SM]).style(
        move |_| container::Style {
            background: Some(Background::Color(surface)),
            border,
            ..container::Style::default()
        },
    );
    tooltip(body, tip, position).delay(TOOLTIP_DELAY).into()
}

pub fn round_face(palette: &Palette, enabled: bool, status: Status) -> button::Style {
    let hovered = matches!(status, Status::Hovered | Status::Pressed);
    let (fill, text_color, edge) = match (enabled, hovered) {
        (false, _) => (palette.surface, palette.fg_dim, palette.line),
        (true, false) => (palette.accent, palette.bg, palette.accent),
        (true, true) => (palette.accent.scale_alpha(0.85), palette.bg, palette.accent),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color,
        border: Border { color: edge, width: 1.0, radius: (ROUND_SIZE / 2.0).into() },
        ..button::Style::default()
    }
}

pub fn round_button<'a>(glyph: &'a str, press: Option<Message>, palette: &Palette) -> Element<'a, Message> {
    let palette = *palette;
    let enabled = press.is_some();
    button_widget(container(text(glyph).size(15.0).font(SANS)).center(Length::Fixed(ROUND_SIZE)))
        .padding(0)
        .on_press_maybe(press)
        .style(move |_, status| round_face(&palette, enabled, status))
        .into()
}

pub fn text_button<'a>(title: &str, press: Option<Message>, look: Look, palette: &Palette) -> Element<'a, Message> {
    let look = if press.is_none() { Look::Disabled } else { look };
    let body = container(content(None, title, true, look, palette.light)).width(Length::Shrink);
    pressable(body.into(), Padding::from([BUTTON_PADDING, LG]), press, look, palette)
}

pub const SMALL_ICON: f32 = 12.0;
pub const SMALL_BUTTON: f32 = 20.0;

fn small_icon_button<'a>(icon: Icon, press: Message, hint: String, palette: &Palette) -> Element<'a, Message> {
    let button = icon_button(icon, SMALL_ICON, SMALL_BUTTON, false, Some(press), palette);
    hinted(button, hint, tooltip::Position::Bottom, palette)
}

pub fn close_button<'a>(press: Message, hint: String, palette: &Palette) -> Element<'a, Message> {
    small_icon_button(Icon::Close, press, hint, palette)
}

pub fn remove_button<'a>(press: Message, hint: String, palette: &Palette) -> Element<'a, Message> {
    small_icon_button(Icon::Delete, press, hint, palette)
}

pub fn compact_toggle<'a>(title: &str, press: Option<Message>, on: bool, palette: &Palette) -> Element<'a, Message> {
    let look = match press {
        None => Look::Disabled,
        Some(_) if on => Look::Chosen,
        Some(_) => Look::Normal,
    };
    let body = content(None, title, true, look, palette.light);
    pressable(body, Padding::from([COMPACT_PADDING, SM]), press, look, palette)
}

pub fn compact_button<'a>(title: &str, press: Option<Message>, palette: &Palette) -> Element<'a, Message> {
    let look = if press.is_none() { Look::Disabled } else { Look::Normal };
    let body = content(None, title, true, look, palette.light);
    pressable(body, Padding::from([COMPACT_PADDING, SM]), press, look, palette)
}

#[cfg(test)]
mod tests;

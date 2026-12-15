use crate::view::radius;
use crate::view::spacing::{MD, SM, XS};
use porthmos_ui::SANS;
use porthmos_ui::button::{self as ui, Kind, Size};
use porthmos_ui::elevation::{Level, floating};
use std::time::Duration;

use iced::widget::button::{self, Status};
use iced::widget::{button as button_widget, container, space, svg, text, tooltip};
use iced::{Background, Border, Color, Element, Length, Padding};

use crate::app::Message;
use crate::icons::{self, Icon};
use crate::shortcuts::{Action, Shortcuts};
use crate::theme::{Palette, mix};

const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
const DISABLED_OPACITY: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Normal,
    Primary,
    Danger,
    Chosen,
    Disabled,
}

fn kind(look: Look) -> Kind {
    match look {
        Look::Normal | Look::Disabled => Kind::Subtle,
        Look::Primary => Kind::Primary,
        Look::Danger => Kind::Danger,
        Look::Chosen => Kind::Chosen,
    }
}

const NAV_ITEM_HEIGHT: f32 = 30.0;
const ROUND_SIZE: f32 = 28.0;
const HOVER_LIFT: f32 = 0.07;

const NAV_PADDING: f32 = 12.0;

fn lifted(palette: &Palette, amount: f32) -> Color {
    mix(palette.surface, palette.fg_bright, amount)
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
            border: Border { radius: radius::CONTROL.into(), ..Border::default() },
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

pub fn icon_button<'a, M: Clone + 'a>(
    icon: Icon, icon_size: f32, size: f32, selected: bool, press: Option<M>, palette: &Palette,
) -> Element<'a, M> {
    let palette = *palette;
    let opacity = if press.is_some() { 1.0 } else { DISABLED_OPACITY };
    let mark = svg(icons::handle(icon, palette.light)).width(icon_size).height(icon_size).opacity(opacity);
    button_widget(container(mark).center(Length::Fixed(size)))
        .padding(0)
        .on_press_maybe(press)
        .style(move |_, status| nav_face(&palette, selected, status))
        .into()
}

pub fn hinted_if<'a, M: Clone + 'a>(
    body: Element<'a, M>, hint: Option<String>, position: tooltip::Position, palette: &Palette,
) -> Element<'a, M> {
    match hint {
        Some(hint) => hinted(body, hint, position, palette),
        None => body,
    }
}

pub fn tool_button<'a>(
    icon: Option<Icon>, title: &str, show_title: bool, hint: String, press: Option<Message>, look: Look,
    palette: &Palette,
) -> Element<'a, Message> {
    let labelled = show_title || icon.is_none();
    let mut built = ui::button(title).kind(if look == Look::Normal { Kind::Ghost } else { kind(look) });
    if let Some(icon) = icon {
        let handle = icons::handle(icon, palette.light);
        built = if labelled { built.icon(handle) } else { built.icon_only(handle) };
    }
    let button = built.padding(if labelled { MD } else { SM }).on_press_maybe(press).view(palette);
    hinted(button, hint, tooltip::Position::Bottom, palette)
}

pub fn hinted<'a, M: Clone + 'a>(
    body: Element<'a, M>, hint: String, position: tooltip::Position, palette: &Palette,
) -> Element<'a, M> {
    hinted_unless(body, hint, position, false, palette)
}

pub fn hinted_unless<'a, M: Clone + 'a>(
    body: Element<'a, M>, hint: String, position: tooltip::Position, hidden: bool, palette: &Palette,
) -> Element<'a, M> {
    let frame = floating(Level::Elevated, radius::FLOATING, palette);
    let tip: Element<'a, M> = if hidden {
        container(space()).into()
    } else {
        container(text(hint).size(porthmos_ui::text::SMALL).color(palette.fg_bright))
            .padding([XS, SM])
            .style(move |_| frame)
            .into()
    };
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
        border: Border { color: edge, width: 1.0, radius: radius::CONTROL.into() },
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

pub fn text_button<'a, M: Clone + 'a>(title: &str, press: Option<M>, look: Look, palette: &Palette) -> Element<'a, M> {
    ui::button(title).kind(kind(look)).on_press_maybe(press).view(palette)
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
    let look = if on && press.is_some() { Look::Chosen } else { Look::Normal };
    ui::button(title).kind(kind(look)).size(Size::Small).on_press_maybe(press).view(palette)
}

pub fn compact_button<'a, M: Clone + 'a>(title: &str, press: Option<M>, palette: &Palette) -> Element<'a, M> {
    ui::button(title).kind(Kind::Subtle).size(Size::Small).on_press_maybe(press).view(palette)
}

#[cfg(test)]
mod tests;

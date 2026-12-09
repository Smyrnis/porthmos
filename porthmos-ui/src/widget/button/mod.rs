use iced::widget::button::{Status, Style};
use iced::widget::{container, row, svg, text};
use iced::{Background, Border, Color, Element, Length, Padding, alignment};

use crate::font::SANS_MEDIUM;
use crate::palette::{Palette, mix};
use crate::{radius, size, spacing, text as scale};

const HOVER: f32 = 0.06;
const PRESS: f32 = 0.11;
const PRIMARY_HOVER: f32 = 0.12;
const PRIMARY_PRESS: f32 = 0.22;
const CHOSEN_TINT: f32 = 0.22;
const CHOSEN_HOVER_TINT: f32 = 0.30;
const CHOSEN_PRESS_TINT: f32 = 0.38;
const DISABLED_FILL: f32 = 0.5;
const DISABLED_ICON: f32 = 0.4;
const OUTLINE: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ghost,
    Subtle,
    Primary,
    Danger,
    Chosen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Large,
    Medium,
    Small,
}

impl Size {
    pub fn height(self) -> f32 {
        match self {
            Size::Large => size::CONTROL_LARGE,
            Size::Medium => size::CONTROL,
            Size::Small => size::CONTROL_SMALL,
        }
    }

    fn padding(self) -> f32 {
        match self {
            Size::Large | Size::Medium => spacing::MD,
            Size::Small => spacing::SM,
        }
    }
}

fn rest(palette: &Palette, kind: Kind) -> Color {
    match kind {
        Kind::Ghost => Color::TRANSPARENT,
        Kind::Subtle | Kind::Danger => palette.raised,
        Kind::Primary => palette.accent,
        Kind::Chosen => mix(palette.surface, palette.accent, CHOSEN_TINT),
    }
}

fn fill(palette: &Palette, kind: Kind, status: Status) -> Color {
    let amount = match status {
        Status::Active => return rest(palette, kind),
        Status::Disabled if kind == Kind::Ghost => return Color::TRANSPARENT,
        Status::Disabled => return palette.raised.scale_alpha(DISABLED_FILL),
        Status::Hovered => (HOVER, PRIMARY_HOVER, CHOSEN_HOVER_TINT),
        Status::Pressed => (PRESS, PRIMARY_PRESS, CHOSEN_PRESS_TINT),
    };
    match kind {
        Kind::Ghost => palette.fg_bright.scale_alpha(amount.0),
        Kind::Subtle => mix(palette.raised, palette.fg_bright, amount.0),
        Kind::Danger if matches!(status, Status::Pressed) => mix(palette.err, palette.fg_bright, PRIMARY_HOVER),
        Kind::Danger => palette.err,
        Kind::Primary => mix(palette.accent, palette.fg_bright, amount.1),
        Kind::Chosen => mix(palette.surface, palette.accent, amount.2),
    }
}

pub fn face(palette: &Palette, kind: Kind, status: Status) -> Style {
    let disabled = matches!(status, Status::Disabled);
    let text_color = match kind {
        _ if disabled => palette.fg_dim,
        Kind::Ghost | Kind::Subtle => palette.fg_bright,
        Kind::Primary => palette.bg,
        Kind::Danger if matches!(status, Status::Hovered | Status::Pressed) => palette.bg,
        Kind::Danger => palette.err,
        Kind::Chosen => palette.fg_focus,
    };
    let outline = if kind == Kind::Chosen && !disabled { OUTLINE } else { 0.0 };
    Style {
        background: Some(Background::Color(fill(palette, kind, status))),
        text_color,
        border: Border { color: palette.accent, width: outline, radius: radius::CONTROL.into() },
        ..Style::default()
    }
}

pub struct Button<M> {
    label: Option<String>,
    icon: Option<svg::Handle>,
    kind: Kind,
    size: Size,
    padding: Option<f32>,
    press: Option<M>,
}

pub fn button<M>(label: impl Into<String>) -> Button<M> {
    Button { label: Some(label.into()), icon: None, kind: Kind::Ghost, size: Size::Medium, padding: None, press: None }
}

impl<M: Clone> Button<M> {
    pub fn icon(mut self, icon: svg::Handle) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn icon_only(mut self, icon: svg::Handle) -> Self {
        self.label = None;
        self.icon(icon)
    }

    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn padding(mut self, horizontal: f32) -> Self {
        self.padding = Some(horizontal);
        self
    }

    pub fn on_press_maybe(mut self, press: Option<M>) -> Self {
        self.press = press;
        self
    }

    pub fn view<'a>(self, palette: &Palette) -> Element<'a, M>
    where
        M: 'a,
    {
        let mut line = row![].spacing(spacing::TIGHT).align_y(alignment::Vertical::Center);
        if let Some(icon) = self.icon {
            let opacity = if self.press.is_some() { 1.0 } else { DISABLED_ICON };
            let tint = (self.kind == Kind::Primary && self.press.is_some()).then_some(palette.bg);
            let mark = svg(icon).width(size::ICON).height(size::ICON).opacity(opacity);
            line = line.push(mark.style(move |_, _| svg::Style { color: tint }));
        }
        if let Some(label) = self.label {
            line = line.push(text(label).size(scale::BODY).font(SANS_MEDIUM));
        }
        let horizontal = self.padding.unwrap_or_else(|| self.size.padding());
        let (palette, kind) = (*palette, self.kind);
        iced::widget::button(container(line).center_y(Length::Fill))
            .padding(Padding { left: horizontal, right: horizontal, ..Padding::ZERO })
            .height(Length::Fixed(self.size.height()))
            .on_press_maybe(self.press)
            .style(move |_, status| face(&palette, kind, status))
            .into()
    }
}

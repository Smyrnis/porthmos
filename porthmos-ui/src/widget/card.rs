use iced::widget::{column, container, text};
use iced::{Background, Border, Element, Length};

use crate::font::SANS_SEMIBOLD;
use crate::palette::Palette;
use crate::{radius, spacing, text as scale};

const OUTLINE: f32 = 1.0;

pub fn heading<'a, M: 'a>(title: String, palette: &Palette) -> Element<'a, M> {
    text(title).size(scale::BODY).font(SANS_SEMIBOLD).color(palette.fg_bright).into()
}

pub fn face(palette: &Palette) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette.surface)),
        border: Border { color: palette.line, width: OUTLINE, radius: radius::CONTROL.into() },
        ..container::Style::default()
    }
}

pub fn card<'a, M: 'a>(header: Element<'a, M>, body: Option<Element<'a, M>>, palette: &Palette) -> Element<'a, M> {
    let mut content = column![header].spacing(spacing::MD);
    if let Some(body) = body {
        content = content.push(body);
    }
    let style = face(palette);
    container(content).padding(spacing::MD).width(Length::Fill).style(move |_| style).into()
}

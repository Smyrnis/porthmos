use iced::widget::{container, space};
use iced::{Background, Border, Color, Element, Length};

use crate::radius;
use crate::text::BODY_LINE;

pub const MARK: f32 = 7.0;
const OUTLINE: f32 = 1.0;

pub fn face(color: Color, filled: bool) -> container::Style {
    container::Style {
        background: filled.then_some(Background::Color(color)),
        border: Border { color, width: OUTLINE, radius: radius::CONTROL.into() },
        ..container::Style::default()
    }
}

pub fn status_mark<'a, M: 'a>(color: Color, filled: bool) -> Element<'a, M> {
    let mark = container(space()).width(Length::Fixed(MARK)).height(Length::Fixed(MARK));
    container(mark.style(move |_| face(color, filled))).center_y(Length::Fixed(BODY_LINE)).into()
}

#[cfg(test)]
mod tests;

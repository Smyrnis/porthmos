use iced::widget::text::{LineHeight, Text, Wrapping};
use iced::{Color, Pixels};

use crate::font::{SANS, SANS_SEMIBOLD};

pub const BODY: f32 = 13.0;
pub const BODY_LINE: f32 = 18.0;
pub const SMALL: f32 = 12.0;
pub const SMALL_LINE: f32 = 16.0;
pub const TITLE: f32 = 20.0;
pub const TITLE_LINE: f32 = 28.0;

fn sized<'a>(content: impl Into<String>, size: f32, line: f32, color: Color) -> Text<'a> {
    iced::widget::text(content.into())
        .size(size)
        .line_height(LineHeight::Absolute(Pixels(line)))
        .font(SANS)
        .color(color)
        .wrapping(Wrapping::None)
}

pub fn body<'a>(content: impl Into<String>, color: Color) -> Text<'a> {
    sized(content, BODY, BODY_LINE, color)
}

pub fn small<'a>(content: impl Into<String>, color: Color) -> Text<'a> {
    sized(content, SMALL, SMALL_LINE, color)
}

pub fn title<'a>(content: impl Into<String>, color: Color) -> Text<'a> {
    sized(content, TITLE, TITLE_LINE, color).font(SANS_SEMIBOLD)
}

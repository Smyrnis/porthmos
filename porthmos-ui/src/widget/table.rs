use iced::widget::{Container, column, container, space};
use iced::{Background, Color, Element, Length, alignment};

use crate::palette::Palette;
use crate::{size, spacing};

const HAIRLINE: f32 = 1.0;

pub fn column_header<'a, M: 'a>(line: impl Into<Element<'a, M>>, palette: &Palette) -> Element<'a, M> {
    let color = palette.line;
    let titles = container(line)
        .padding([0.0, spacing::MD + spacing::SM])
        .width(Length::Fill)
        .height(Length::Fixed(size::COLUMN_HEADER))
        .align_y(alignment::Vertical::Center)
        .clip(true);
    let rule = container(space())
        .width(Length::Fill)
        .height(Length::Fixed(HAIRLINE))
        .style(move |_| container::Style { background: Some(Background::Color(color)), ..Default::default() });
    column![titles, rule].width(Length::Fill).into()
}

pub fn row_background(selected: bool, palette: &Palette) -> Color {
    if selected { palette.row_focus } else { Color::TRANSPARENT }
}

pub fn table_row<'a, M: 'a>(line: impl Into<Element<'a, M>>, selected: bool, palette: &Palette) -> Container<'a, M> {
    let background = row_background(selected, palette);
    container(line)
        .padding([0.0, spacing::SM])
        .width(Length::Fill)
        .height(Length::Fixed(size::ROW))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(move |_| container::Style { background: Some(Background::Color(background)), ..Default::default() })
}

use iced::widget::{Row, container, row, space, text};
use iced::{Alignment, Element, Length, alignment};

use crate::font::{SANS, SANS_SEMIBOLD};
use crate::palette::Palette;
use crate::{size, spacing, text as scale};

pub fn page_header<'a, M: 'a>(
    title: String, summary: Option<String>, controls: Vec<Element<'a, M>>, palette: &Palette,
) -> Element<'a, M> {
    let mut line = row![text(title).size(scale::TITLE).font(SANS_SEMIBOLD).color(palette.fg_bright)]
        .spacing(spacing::MD)
        .align_y(Alignment::Center);
    if let Some(summary) = summary {
        let summary = text(summary).size(scale::BODY).font(SANS).color(palette.fg_muted);
        line = line.push(summary.wrapping(text::Wrapping::None));
    }
    let controls = Row::with_children(controls).spacing(spacing::SM).align_y(Alignment::Center);
    container(line.push(space().width(Length::Fill)).push(controls))
        .padding([0.0, spacing::LG])
        .width(Length::Fill)
        .height(Length::Fixed(size::PAGE_HEADER))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::font::SANS;
use crate::palette::Palette;
use crate::{spacing, text as scale};

pub fn form_row<'a, M: 'a>(
    label: String, help: Option<String>, control: Element<'a, M>, stacked: bool, palette: &Palette,
) -> Element<'a, M> {
    let mut told = column![text(label).size(scale::BODY).font(SANS).color(palette.fg)].spacing(spacing::XXS);
    if let Some(help) = help {
        told = told.push(text(help).size(scale::SMALL).font(SANS).color(palette.fg_dim));
    }
    if stacked {
        column![told, control].spacing(spacing::TIGHT).width(Length::Fill).into()
    } else {
        row![container(told).width(Length::Fill), control]
            .spacing(spacing::LG)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into()
    }
}

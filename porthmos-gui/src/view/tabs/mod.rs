use iced::widget::{button, container, mouse_area, row, space, svg};
use iced::{Alignment, Background, Border, Element, Length};
use porthmos_core::i18n::label as tr;

use super::button::flat;
use super::{bold_label, filled, label, radius};
use crate::app::{App, Message};
use crate::geometry::TAB_HEIGHT;
use crate::icons::{self, Icon};
use crate::theme::Palette;

const TAB_INSET: f32 = 3.0;
const CLOSE_SIZE: f32 = 14.0;

fn close_button<'a>(index: usize, palette: &Palette) -> Element<'a, Message> {
    button(svg(icons::handle(Icon::Close, palette.light)).width(CLOSE_SIZE).height(CLOSE_SIZE))
        .padding(2)
        .on_press(Message::TabClosed(index))
        .style(flat(palette, palette.fg_bright, true))
        .into()
}

pub fn tab_face(palette: &Palette, active: bool) -> container::Style {
    container::Style {
        background: active.then_some(Background::Color(palette.row_focus_inactive)),
        border: Border { radius: radius::CONTROL.into(), ..Border::default() },
        ..container::Style::default()
    }
}

pub fn strip(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let local_active = app.sessions().is_empty() || app.active_side() == crate::app::PanelSide::Local;
    let local_color = if local_active { palette.fg_bright } else { palette.fg_muted };
    let mut tabs = row![container(label(tr("Local"), local_color)).padding([6.0, 14.0])].align_y(Alignment::Center);
    for (index, tab) in app.sessions().names().into_iter().enumerate() {
        let tier = app.manager().entries().iter().find(|entry| entry.name == tab.name).and_then(|entry| entry.tier());
        let (title, color) = match (tab.healthy, tab.active) {
            (false, _) => (format!("! {}", tab.name), palette.err),
            (true, true) => (tab.name, palette.fg_bright),
            (true, false) => (tab.name, palette.fg_muted),
        };
        let text = if tab.active { bold_label(title, color) } else { label(title, color) };
        let mut body = row![container(text).padding(iced::Padding { right: 4.0, left: 12.0, ..iced::Padding::ZERO })]
            .spacing(2)
            .height(Length::Fill)
            .align_y(Alignment::Center);
        if let Some(tier) = tier {
            body = body.push(super::environment::badge(tier, palette));
        }
        let face = tab_face(palette, tab.active);
        let tab = container(body.push(close_button(index, palette)))
            .padding(iced::Padding { right: 6.0, ..iced::Padding::ZERO })
            .height(Length::Fixed(TAB_HEIGHT - 2.0 * TAB_INSET))
            .style(move |_| face);
        tabs = tabs.push(mouse_area(tab).on_press(Message::TabClicked(index)));
    }
    tabs = tabs.push(space().width(Length::Fill)).push(super::connections::button(palette));
    container(tabs)
        .width(Length::Fill)
        .height(Length::Fixed(TAB_HEIGHT))
        .align_y(iced::alignment::Vertical::Center)
        .style(filled(palette.surface))
        .into()
}

#[cfg(test)]
mod tests;

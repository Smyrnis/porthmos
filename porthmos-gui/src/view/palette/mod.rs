use crate::view::radius;
use crate::view::spacing::{MD, SNUG};
use iced::widget::{column, container, mouse_area, row, scrollable, space, text_input};
use iced::{Alignment, Border, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_ui::SANS;

use super::tools::palette_list_height;
use super::{filled, label};
use crate::app::{App, Message};
use crate::geometry::ROW_HEIGHT;
use crate::palette::{Entry, Group, PaletteState};
use crate::theme::Palette;

const HINT_MARGIN: f32 = 20.0;
fn no_matches() -> String {
    tr("No matches.")
}
pub fn more_hint(shown: usize, total: usize) -> Option<String> {
    (total > shown)
        .then(|| i18n::text_with("gui.palette.more", &[("shown", &shown.to_string()), ("total", &total.to_string())]))
}

fn placeholder() -> String {
    tr("Type a command, @host or #file")
}

pub fn group_title(group: Group) -> String {
    tr(match group {
        Group::Commands => "Commands",
        Group::Hosts => "Connections",
        Group::Files => "Files",
    })
}

fn heading<'a>(group: Group, palette: &Palette) -> Element<'a, Message> {
    container(label(group_title(group), palette.fg_dim))
        .padding([0.0, SNUG])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .into()
}

fn entry_row<'a>(palette: &Palette, index: usize, entry: &Entry, selected: bool) -> Element<'a, Message> {
    let name_color = if selected { palette.fg_focus } else { palette.fg };
    let accent = if selected { palette.accent } else { iced::Color::TRANSPARENT };
    let hint = entry.hint.clone().unwrap_or_default();
    let line = row![
        container(space()).width(Length::Fixed(2.0)).height(Length::Fill).style(filled(accent)),
        space().width(Length::Fixed(8.0)),
        container(label(entry.label.clone(), name_color)).width(Length::FillPortion(3)).clip(true),
        container(label(hint, palette.fg_dim))
            .width(Length::FillPortion(1))
            .clip(true)
            .align_x(alignment::Horizontal::Right),
        space().width(Length::Fixed(HINT_MARGIN)),
    ]
    .align_y(Alignment::Center);
    let background = if selected { palette.row_focus } else { iced::Color::TRANSPARENT };
    let line =
        container(line).width(Length::Fill).height(Length::Fixed(ROW_HEIGHT)).clip(true).style(filled(background));
    mouse_area(line)
        .on_press(Message::PaletteRowPressed(index))
        .on_double_click(Message::PaletteRowActivated(index))
        .into()
}

pub fn body<'a>(app: &'a App, state: &'a PaletteState) -> Element<'a, Message> {
    let palette = app.palette();
    let input = text_input(&placeholder(), state.query())
        .style(crate::view::input::style(palette))
        .id(App::palette_input_id())
        .on_input(Message::PaletteTyped)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let mut rows = column![];
    for (index, entry) in state.hits().into_iter().enumerate() {
        if let Some(group) = state.heading_before(index) {
            rows = rows.push(heading(group, palette));
        }
        rows = rows.push(entry_row(palette, index, entry, state.selected() == index));
    }
    if state.hit_count() == 0 {
        rows = rows.push(container(label(no_matches(), palette.fg_dim)).padding(MD));
    }
    if let Some(hint) = more_hint(state.hit_count(), state.total_matches()) {
        rows = rows.push(container(label(hint, palette.fg_dim)).padding(MD));
    }
    let list = scrollable(rows)
        .style(crate::view::scroll::style(palette))
        .id(App::tool_list_id())
        .width(Length::Fill)
        .height(Length::Fixed(palette_list_height(app.window_size())));
    let border = Border { color: palette.line, width: 1.0, radius: radius::CONTROL.into() };
    let boxed = container(list).style(move |_| container::Style { border, ..container::Style::default() });
    let footer = container(label(i18n::text("gui.palette.keys"), palette.fg_dim))
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center);
    column![input, boxed, footer].spacing(SNUG).into()
}

#[cfg(test)]
mod tests;

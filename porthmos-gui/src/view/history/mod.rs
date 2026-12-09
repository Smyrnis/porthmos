use iced::widget::{column, container, mouse_area, row, scrollable, space, text_input};
use iced::{Alignment, Element, Length, alignment};
use porthmos_core::history::HistoryEntry;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_ui::SANS;
use porthmos_ui::table::column_header;

use super::button::{Look, text_button};
use super::spacing::{MD, SM};
use super::text_fit::fit;
use super::{bold_label, filled, hairline_across, label};
use crate::app::{App, Message};
use crate::geometry::{COLUMN_HEADER_HEIGHT, DRAWER_HEADER_HEIGHT, HAIRLINE, ROW_HEIGHT, drawer_height};
use crate::history_view::{HistoryState, row_text, row_time};

pub const BAR_HEIGHT: f32 = 36.0;
const TIME_WIDTH: f32 = 130.0;
const TITLE_CELLS: usize = 40;

const PAGE_SHARE: f32 = 0.5;
const PAGE_TITLE_HEIGHT: f32 = COLUMN_HEADER_HEIGHT + HAIRLINE;

pub fn page_height(workspace_height: f32) -> f32 {
    (workspace_height * PAGE_SHARE).floor()
}

pub fn page_list_height(workspace_height: f32) -> f32 {
    (page_height(workspace_height) - PAGE_TITLE_HEIGHT - BAR_HEIGHT - HAIRLINE).max(ROW_HEIGHT)
}

pub fn page(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let title = column_header(bold_label(tr("Finished"), palette.fg_bright), palette);
    container(column![title, view(app)])
        .width(Length::Fill)
        .height(Length::Fixed(page_height(app.frame().workspace.height)))
        .into()
}

pub fn history_hint(visible: usize, total: usize) -> Option<String> {
    match (visible, total) {
        (0, 0) => Some(i18n::text("gui.history.empty")),
        (0, _) => Some(i18n::text("gui.history.no_match")),
        _ => None,
    }
}

pub fn list_height(window_height: f32) -> f32 {
    (drawer_height(window_height) - DRAWER_HEADER_HEIGHT - BAR_HEIGHT - 2.0 * HAIRLINE).max(ROW_HEIGHT)
}

fn history_row<'a>(app: &App, index: usize, entry: &HistoryEntry, selected: bool) -> Element<'a, Message> {
    let palette = app.palette();
    let (title, summary) = row_text(entry);
    let focused = selected && app.history_focused();
    let name_color = if focused { palette.fg_focus } else { palette.fg };
    let line = row![
        label(row_time(entry, &chrono::Local), palette.fg_dim).width(Length::Fixed(TIME_WIDTH)),
        container(label(fit(&title, TITLE_CELLS), name_color)).width(Length::FillPortion(2)).clip(true),
        container(label(summary, palette.fg_dim)).width(Length::FillPortion(3)).clip(true),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    let background = match (selected, focused) {
        (true, true) => palette.row_focus,
        (true, false) => palette.row_focus_inactive,
        _ => iced::Color::TRANSPARENT,
    };
    let line = container(line)
        .padding([0.0, MD])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(background));
    mouse_area(line)
        .on_press(Message::HistoryRowPressed(index))
        .on_double_click(Message::HistoryRowActivated(index))
        .into()
}

fn bar<'a>(app: &'a App, state: &'a HistoryState) -> Element<'a, Message> {
    let palette = app.palette();
    let input = text_input(&tr("Filter transfers"), state.filter())
        .style(crate::view::input::style(palette))
        .id(App::history_filter_id())
        .on_input(Message::HistoryFilterTyped)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let clear = (state.total() > 0).then_some(Message::HistoryClearPressed);
    let details = state.selected().is_some().then_some(Message::HistoryDetailsPressed);
    let line = row![
        input,
        text_button(&tr("Clear"), clear, Look::Normal, palette),
        text_button(&tr("Details"), details, Look::Normal, palette),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    container(line)
        .padding([0.0, MD])
        .width(Length::Fill)
        .height(Length::Fixed(BAR_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let Some(state) = app.history() else {
        return space().into();
    };
    let visible = state.visible();
    let mut rows = column![];
    for (index, entry) in visible.iter().enumerate() {
        rows = rows.push(history_row(app, index, entry, state.selected_row() == Some(index)));
    }
    if let Some(hint) = history_hint(visible.len(), state.total()) {
        rows = rows.push(container(label(hint, palette.fg_dim)).padding(MD));
    }
    let list = scrollable(rows)
        .style(crate::view::scroll::style(palette))
        .id(App::history_list_id())
        .on_scroll(|viewport| Message::HistoryScrolled(viewport.absolute_offset().y))
        .width(Length::Fill)
        .height(Length::Fill);
    column![bar(app, state), hairline_across(palette), list].into()
}

#[cfg(test)]
mod tests;

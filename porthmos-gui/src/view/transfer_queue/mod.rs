use iced::widget::{column, container, responsive, row, scrollable, space, text_input, tooltip};
use iced::{Alignment, Element, Length, alignment};
use porthmos_core::i18n::label as tr;
use porthmos_core::transfer::Direction;
use porthmos_core::transfer::rows::{QueueRow, RowState, percent_of};
use porthmos_ui::SANS;

use super::button::{compact_button, hinted};
use super::file_list::{PADDING, line_cells};
use super::spacing::{LG, SM};
use super::text_fit::fit;
use super::{filled, hairline_across, label};
use crate::app::{App, Message};
use crate::geometry::{DRAWER_HEADER_HEIGHT, HAIRLINE, drawer_height};
use crate::theme::Palette;
use crate::transfers::{
    QUEUE_HEADER_HEIGHT, QUEUE_ROW_HEIGHT, RowButton, failure_detail, failure_text, format_speed_limit, queue_window,
    row_buttons, state_word,
};

const BAR_WIDTH: f32 = 110.0;
const BAR_HEIGHT: f32 = 6.0;
const GLYPH_WIDTH: f32 = 22.0;
const COUNT_WIDTH: f32 = 70.0;
const PERCENT_WIDTH: f32 = 52.0;
const STATE_WIDTH: f32 = 180.0;
const BUTTONS_WIDTH: f32 = 260.0;
const TOGGLE_WIDTH: f32 = 84.0;
const SPEED_FIELD_WIDTH: f32 = 84.0;
const FIXED_WIDTH: f32 = GLYPH_WIDTH + COUNT_WIDTH + BAR_WIDTH + PERCENT_WIDTH + STATE_WIDTH + BUTTONS_WIDTH;

pub fn fill_width(total: f32, percent: u8) -> f32 {
    total * f32::from(percent.min(100)) / 100.0
}

pub fn direction_glyph(direction: Direction) -> &'static str {
    match direction {
        Direction::Upload => "↑",
        Direction::Download => "↓",
    }
}

pub fn row_text(row: &QueueRow) -> String {
    let same_file = row.failure.as_ref().is_some_and(|failure| failure.file == row.label);
    let failure = if same_file { failure_detail(row) } else { failure_text(row) };
    match failure {
        Some(failure) => format!("{}  ·  {failure}", row.label),
        None => row.label.clone(),
    }
}

pub fn row_hint(row: &QueueRow) -> Option<String> {
    row.failure.as_ref().map(|_| row_text(row))
}

pub fn progress(row: &QueueRow) -> Option<u8> {
    match row.state {
        RowState::Scanning | RowState::AwaitingAnswer => None,
        RowState::Done => Some(percent_of(row.bytes_done, row.bytes_total)),
        _ if row.bytes_total == 0 => None,
        _ => Some(percent_of(row.bytes_done, row.bytes_total)),
    }
}

pub fn percent_text(row: &QueueRow) -> String {
    progress(row).map_or_else(String::new, |percent| format!("{percent}%"))
}

fn state_color(row: &QueueRow, palette: &Palette) -> iced::Color {
    match row.state {
        RowState::Done => palette.ok_dim,
        RowState::Failed | RowState::PartlyFailed(_) => palette.err,
        _ => palette.fg_muted,
    }
}

fn button<'a>(title: &str, message: Message, palette: &Palette) -> Element<'a, Message> {
    compact_button(title, Some(message), palette)
}

fn bar<'a>(row: &QueueRow, palette: &Palette) -> Element<'a, Message> {
    let percent = progress(row).unwrap_or(0);
    let fill = container(space())
        .width(Length::Fixed(fill_width(BAR_WIDTH, percent)))
        .height(Length::Fixed(BAR_HEIGHT))
        .style(filled(palette.accent));
    container(fill)
        .width(Length::Fixed(BAR_WIDTH))
        .height(Length::Fixed(BAR_HEIGHT))
        .style(filled(palette.line_strong))
        .into()
}

pub fn button_width(action: RowButton) -> Option<f32> {
    matches!(action, RowButton::Pause | RowButton::Resume).then_some(TOGGLE_WIDTH)
}

fn row_view<'a>(row: &QueueRow, cells: usize, palette: &Palette) -> Element<'a, Message> {
    let text_color = match row.state {
        RowState::Failed | RowState::PartlyFailed(_) => palette.err,
        RowState::Done | RowState::Cancelled => palette.fg_muted,
        _ => palette.fg,
    };
    let mut buttons = row![].spacing(crate::view::spacing::XS);
    for action in row_buttons(row) {
        let press = button(&action.title(), Message::QueueRowPressed(row.kind, action), palette);
        buttons = buttons.push(match button_width(action) {
            Some(width) => container(press).width(Length::Fixed(width)).into(),
            None => press,
        });
    }
    let text_cell = label(fit(&row_text(row), cells), text_color).width(Length::Fill);
    let text_cell: Element<'a, Message> = match row_hint(row) {
        Some(hint) => hinted(text_cell.into(), hint, tooltip::Position::Top, palette),
        None => text_cell.into(),
    };
    let line = row![
        label(direction_glyph(row.direction), palette.fg_dim).width(Length::Fixed(GLYPH_WIDTH)),
        container(text_cell).width(Length::Fill),
        label(format!("{}/{}", row.files_done, row.files_total), palette.fg_muted)
            .width(Length::Fixed(COUNT_WIDTH))
            .align_x(alignment::Horizontal::Right),
        container(bar(row, palette)).padding([0.0, SM]),
        label(percent_text(row), palette.fg_muted)
            .width(Length::Fixed(PERCENT_WIDTH))
            .align_x(alignment::Horizontal::Right),
        label(format!("  {}", state_word(row)), state_color(row, palette)).width(Length::Fixed(STATE_WIDTH)),
        container(buttons).width(Length::Fixed(BUTTONS_WIDTH)),
    ]
    .align_y(Alignment::Center);
    container(line)
        .padding([0.0, PADDING])
        .width(Length::Fill)
        .height(Length::Fixed(QUEUE_ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(palette.bg))
        .into()
}

fn header<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let queue = app.queue();
    let shown = match queue.speed_text() {
        Some(text) => text.to_string(),
        None => format_speed_limit(app.transfer_speed_limit()),
    };
    let field = text_input("off", &shown)
        .style(crate::view::input::style(palette))
        .on_input(Message::SpeedLimitTyped)
        .on_submit(Message::SpeedLimitSubmitted)
        .size(porthmos_ui::text::SMALL)
        .font(SANS)
        .width(Length::Fixed(SPEED_FIELD_WIDTH));
    let mut line = row![
        label(app.transfer_summary().unwrap_or_default(), palette.accent),
        space().width(Length::Fill),
        label(tr("Speed limit "), palette.fg_dim),
        field,
    ]
    .align_y(Alignment::Center);
    if let Some(error) = queue.speed_error() {
        line = line.push(label(format!("  {}", fit(error, 60)), palette.err));
    }
    let actions = row![
        button(&tr("Clear finished"), Message::QueueClearFinished, palette),
        button(&tr("Cancel all"), Message::QueueCancelAll, palette),
    ]
    .spacing(SM);
    line = line.push(space().width(Length::Fixed(LG))).push(actions);
    container(line)
        .padding([0.0, PADDING])
        .width(Length::Fill)
        .height(Length::Fixed(QUEUE_HEADER_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .style(filled(palette.bg))
        .into()
}

fn list<'a>(app: &'a App, cells: usize) -> Element<'a, Message> {
    let palette = app.palette();
    let rows = app.transfers().rows();
    if rows.is_empty() {
        return container(label(tr("No transfers"), palette.fg_dim))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .into();
    }
    let range = queue_window(rows.len(), app.queue().scroll(), list_height(app.window_size().height));
    let mut content = column![space().height(Length::Fixed(range.start as f32 * QUEUE_ROW_HEIGHT))];
    for row in &rows[range.clone()] {
        content = content.push(row_view(row, cells, palette));
    }
    content = content.push(space().height(Length::Fixed((rows.len() - range.end) as f32 * QUEUE_ROW_HEIGHT)));
    scrollable(content)
        .style(crate::view::scroll::style(palette))
        .on_scroll(|viewport| Message::QueueScrolled(viewport.absolute_offset().y))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub fn list_height(window_height: f32) -> f32 {
    (drawer_height(window_height) - DRAWER_HEADER_HEIGHT - QUEUE_HEADER_HEIGHT - 2.0 * HAIRLINE).max(QUEUE_ROW_HEIGHT)
}

pub fn view(app: &App) -> Element<'_, Message> {
    responsive(move |size| {
        let palette = app.palette();
        let cells = line_cells((size.width - FIXED_WIDTH).max(0.0));
        column![header(app, palette), hairline_across(palette), list(app, cells)].into()
    })
    .into()
}

#[cfg(test)]
mod tests;

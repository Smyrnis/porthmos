use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{column, container, rich_text, row, scrollable, space, span, text};
use iced::{Color, Element, Font, Length};
use porthmos_core::TokenKind;
use porthmos_core::edit::printable;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_ui::code_mono;

use super::button::{Look, text_button};
use super::spacing::MD;
use super::tools::preview_list_height;
use super::{bold_label, hairline_across, label};
use crate::app::{App, Message};
use crate::preview_view::{Piece, PreviewState, PreviewStatus, visible_window};
use crate::search::SearchPreview;
use crate::theme::Palette;

pub const ROW_HEIGHT: f32 = 18.0;
const FONT_SIZE: f32 = 13.0;
const CHARACTER_WIDTH: f32 = 8.0;
const SIDE_PADDING: f32 = 8.0;
const GUTTER_GAP: f32 = 12.0;

/// Width of the line-number column for a file of `total` rows (monospace cells).
pub fn gutter_width(total: usize) -> f32 {
    total.max(1).to_string().len() as f32 * CHARACTER_WIDTH
}

pub fn kind_color(kind: TokenKind, palette: &Palette) -> Color {
    match kind {
        TokenKind::Plain | TokenKind::Operator | TokenKind::Punctuation => palette.fg,
        TokenKind::Comment => palette.fg_dim,
        TokenKind::String => palette.syntax_string,
        TokenKind::Number | TokenKind::Constant => palette.syntax_number,
        TokenKind::Keyword => palette.syntax_keyword,
        TokenKind::Type => palette.syntax_type,
        TokenKind::Function => palette.syntax_function,
        TokenKind::Error => palette.err,
        TokenKind::Warn => palette.warn,
    }
}

pub fn single_plain(pieces: &[Piece]) -> Option<&str> {
    match pieces {
        [piece] if piece.kind == TokenKind::Plain => Some(&piece.text),
        _ => None,
    }
}

fn code_row<'a>(number: usize, gutter: f32, pieces: Vec<Piece>, palette: &Palette) -> Element<'a, Message> {
    let line: Element<'a, Message> = match single_plain(&pieces) {
        Some(plain) => {
            text(plain.to_string()).size(FONT_SIZE).font(code_mono()).color(palette.fg).wrapping(Wrapping::None).into()
        }
        None => {
            let spans: Vec<_> = pieces
                .into_iter()
                .map(|piece| span::<(), Font>(piece.text).color(kind_color(piece.kind, palette)))
                .collect();
            rich_text::<(), Message, _, _>(spans).size(FONT_SIZE).font(code_mono()).wrapping(Wrapping::None).into()
        }
    };
    let number =
        text(number.to_string()).size(FONT_SIZE).font(code_mono()).color(palette.fg_dim).wrapping(Wrapping::None);
    let number = container(number).width(Length::Fixed(gutter)).align_x(iced::alignment::Horizontal::Right);
    row![number, space().width(Length::Fixed(GUTTER_GAP)), line]
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([0.0, SIDE_PADDING])
        .into()
}

struct Scrolling {
    id: iced::widget::Id,
    offset: f32,
    on_scroll: fn(f32) -> Message,
}

fn rows_view<'a>(
    state: &'a PreviewState, palette: &Palette, viewport: f32, scrolling: Scrolling,
) -> Element<'a, Message> {
    let total = state.row_count();
    let (first, count) = visible_window(scrolling.offset, viewport, total, ROW_HEIGHT);
    let mut lines = column![space().height(Length::Fixed(first as f32 * ROW_HEIGHT))];
    let gutter = gutter_width(total);
    for (offset, line) in state.rows(first, count).into_iter().enumerate() {
        lines = lines.push(code_row(first + offset + 1, gutter, line, palette));
    }
    let below = total.saturating_sub(first + count);
    lines = lines.push(space().height(Length::Fixed(below as f32 * ROW_HEIGHT)));
    let width = state.columns() as f32 * CHARACTER_WIDTH + gutter + GUTTER_GAP + 2.0 * SIDE_PADDING;
    let content = container(lines).width(Length::Fixed(width));
    scrollable(content)
        .style(crate::view::scroll::style(palette))
        .id(scrolling.id)
        .direction(Direction::Both { vertical: Scrollbar::default(), horizontal: Scrollbar::default() })
        .on_scroll(move |viewport| (scrolling.on_scroll)(viewport.absolute_offset().y))
        .width(Length::Fill)
        .height(Length::Fixed(viewport))
        .into()
}

fn failure_text(message: &porthmos_core::Message) -> String {
    message.to_string().lines().map(printable).collect::<Vec<_>>().join("\n")
}

fn notice<'a>(text: String, color: iced::Color, height: f32) -> Element<'a, Message> {
    container(label(text, color)).padding(MD).width(Length::Fill).height(Length::Fixed(height)).into()
}

pub fn pane<'a>(app: &'a App, state: &'a SearchPreview, height: f32) -> Element<'a, Message> {
    let palette = app.palette();
    let content: Element<'a, Message> = match state {
        SearchPreview::Folder(name) => {
            notice(i18n::text_with("gui.preview.folder", &[("name", name)]), palette.fg_dim, height)
        }
        SearchPreview::File(file) => match file.status() {
            PreviewStatus::Loading => notice(tr("Loading…"), palette.fg_dim, height),
            PreviewStatus::Failed(message) => notice(failure_text(message), palette.err, height),
            PreviewStatus::Ready(_) => rows_view(
                file,
                palette,
                height,
                Scrolling {
                    id: App::search_preview_id(),
                    offset: app.search_preview_scroll(),
                    on_scroll: Message::SearchPreviewScrolled,
                },
            ),
        },
    };
    container(content).into()
}

pub fn body<'a>(app: &'a App, state: &'a PreviewState) -> Element<'a, Message> {
    let palette = app.palette();
    let viewport = preview_list_height(app.window_size());
    let content: Element<'a, Message> = match state.status() {
        PreviewStatus::Loading => notice(tr("Loading…"), palette.fg_dim, viewport),
        PreviewStatus::Failed(message) => notice(failure_text(message), palette.err, viewport),
        PreviewStatus::Ready(_) => rows_view(
            state,
            palette,
            viewport,
            Scrolling { id: App::tool_list_id(), offset: app.tool_scroll(), on_scroll: Message::PreviewScrolled },
        ),
    };
    column![
        row![
            bold_label(state.title(), palette.fg_bright),
            space().width(Length::Fill),
            label(state.info_text(), palette.fg_dim)
        ],
        hairline_across(palette),
        content,
        hairline_across(palette),
        row![space().width(Length::Fill), text_button(&tr("Close"), Some(Message::ToolClosed), Look::Primary, palette)],
    ]
    .spacing(MD)
    .into()
}

#[cfg(test)]
mod tests;

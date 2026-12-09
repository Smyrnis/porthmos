//! The few Markdown forms models actually use in an answer: headings, bullets, fenced code, tables kept as
//! aligned text, **bold** and `code`. Everything else is shown as the text it is.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, rich_text, span};
use iced::{Element, Length};
use porthmos_ui::{SANS, SANS_SEMIBOLD, code_mono};

use super::boxed;
use crate::app::Message;
use crate::theme::Palette;
use crate::view::spacing::{SM, XS};
use crate::view::text_fit::multiline;

const BODY_SIZE: f32 = 13.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Plain(String),
    Bold(String),
    Code(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Line(Vec<Piece>),
    Heading(String),
    Bullet(Vec<Piece>),
    Block(String),
    Gap,
}

pub fn parse(text: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut fenced: Option<Vec<&str>> = None;
    let mut table: Vec<&str> = Vec::new();
    let flush_table = |table: &mut Vec<&str>, parts: &mut Vec<Part>| {
        if !table.is_empty() {
            parts.push(Part::Block(table.join("\n")));
            table.clear();
        }
    };
    for line in text.lines() {
        if let Some(code) = fenced.as_mut() {
            if line.trim_start().starts_with("```") {
                parts.push(Part::Block(code.join("\n")));
                fenced = None;
            } else {
                code.push(line);
            }
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            flush_table(&mut table, &mut parts);
            fenced = Some(Vec::new());
        } else if trimmed.starts_with('|') {
            table.push(line);
        } else {
            flush_table(&mut table, &mut parts);
            parts.push(parse_line(line));
        }
    }
    flush_table(&mut table, &mut parts);
    if let Some(code) = fenced {
        parts.push(Part::Block(code.join("\n")));
    }
    parts
}

fn parse_line(line: &str) -> Part {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return Part::Gap;
    }
    let hashes = trimmed.chars().take_while(|character| *character == '#').count();
    if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        return Part::Heading(trimmed[hashes..].trim().to_string());
    }
    if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        return Part::Bullet(inline(item));
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && trimmed[digits..].starts_with(". ") {
        return Part::Bullet(inline(&format!("{} {}", &trimmed[..=digits], trimmed[digits + 2..].trim_start())));
    }
    Part::Line(inline(line))
}

fn inline(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let marker = if rest.starts_with("**") {
            Some(("**", true))
        } else if rest.starts_with('`') {
            Some(("`", false))
        } else {
            None
        };
        let closed = marker.and_then(|(mark, bold)| {
            let inner = &rest[mark.len()..];
            inner.find(mark).filter(|end| *end > 0).map(|end| (mark.len(), end, bold))
        });
        match closed {
            Some((open, end, bold)) => {
                if !plain.is_empty() {
                    pieces.push(Piece::Plain(std::mem::take(&mut plain)));
                }
                let inner = rest[open..open + end].to_string();
                pieces.push(if bold { Piece::Bold(inner) } else { Piece::Code(inner) });
                rest = &rest[open + end + open..];
            }
            None => {
                let next = rest.chars().next().map_or(0, char::len_utf8);
                plain.push_str(&rest[..next]);
                rest = &rest[next..];
            }
        }
    }
    if !plain.is_empty() {
        pieces.push(Piece::Plain(plain));
    }
    pieces
}

fn spans<'a>(pieces: &[Piece], palette: &Palette) -> Vec<iced::widget::text::Span<'a, (), iced::Font>> {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Plain(text) => span(text.clone()).color(palette.fg).font(SANS),
            Piece::Bold(text) => span(text.clone()).color(palette.fg_bright).font(SANS_SEMIBOLD),
            Piece::Code(text) => span(text.clone()).color(palette.fg_bright).font(code_mono()),
        })
        .collect()
}

fn rich<'a>(pieces: &[Piece], palette: &Palette) -> Element<'a, Message> {
    rich_text::<(), Message, _, _>(spans(pieces, palette)).size(BODY_SIZE).wrapping(Wrapping::WordOrGlyph).into()
}

pub fn view<'a>(text: &str, palette: &Palette) -> Element<'a, Message> {
    let mut shown = column![].spacing(XS);
    for part in parse(text) {
        shown = shown.push(match part {
            Part::Line(pieces) => rich(&pieces, palette),
            Part::Gap => iced::widget::space().height(Length::Fixed(XS)).into(),
            Part::Heading(title) => rich(&[Piece::Bold(title)], palette),
            Part::Bullet(mut pieces) => {
                pieces.insert(0, Piece::Plain("\u{2022} ".to_string()));
                rich(&pieces, palette)
            }
            Part::Block(code) => container(
                rich_text::<(), Message, _, _>([span(multiline(&code)).color(palette.fg).font(code_mono())])
                    .size(BODY_SIZE)
                    .wrapping(Wrapping::WordOrGlyph),
            )
            .padding(SM)
            .width(Length::Fill)
            .style(boxed(palette.surface, palette.surface))
            .into(),
        });
    }
    shown.into()
}

#[cfg(test)]
mod tests;

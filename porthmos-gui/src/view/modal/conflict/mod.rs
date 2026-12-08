use crate::view::spacing::{SM, XS};
use chrono::Local;
use iced::widget::{checkbox, column, row};
use iced::{Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::transfer::conflicts::Resolution;
use porthmos_core::transfer::plan::ExistingFile;

use super::{body_text, button};
use crate::app::Message;
use crate::conflicts::ConflictView;
use crate::theme::Palette;
use crate::view::{format, label};

const COLUMN_WIDTH: f32 = 190.0;
const LABEL_WIDTH: f32 = 80.0;
const NONE: &str = "—";

pub fn existing_text(file: Option<ExistingFile>) -> (String, String) {
    match file {
        Some(file) => {
            let modified = match format::modified(file.modified, &Local) {
                text if text.is_empty() => NONE.to_string(),
                text => text,
            };
            (format::size(file.size, false), modified)
        }
        None => (NONE.to_string(), NONE.to_string()),
    }
}

pub fn new_text(view: &ConflictView) -> (String, String) {
    let modified = match format::modified(view.new_modified, &Local) {
        text if text.is_empty() => NONE.to_string(),
        text => text,
    };
    let modified = match view.freshness() {
        Some(word) => {
            i18n::text_with("gui.conflict.modified_word", &[("modified", &modified), ("word", &i18n::label(word))])
        }
        None => modified,
    };
    (format::size(view.new_size, false), modified)
}

pub fn partial_text(view: &ConflictView) -> Option<String> {
    view.partial.map(|partial| {
        let size = format::size(partial.size, false);
        i18n::text_with("gui.conflict.partial", &[("size", &size)])
    })
}

pub fn title(view: &ConflictView) -> String {
    if view.existing.is_some() { tr("File already exists") } else { tr("File was partly copied before") }
}

pub fn apply_text() -> String {
    tr("Apply to the rest of this batch")
}

fn line<'a>(title: &str, existing: String, new: String, palette: &Palette) -> Element<'a, Message> {
    row![
        label(title.to_string(), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)),
        label(existing, palette.fg).width(Length::Fixed(COLUMN_WIDTH)),
        label(new, palette.fg_bright).width(Length::Fixed(COLUMN_WIDTH)),
    ]
    .into()
}

pub fn heading(view: &ConflictView) -> String {
    let (index, total) = ((view.index + 1).to_string(), view.total.to_string());
    let values = [("name", view.file_name.as_str()), ("index", &index), ("total", &total)];
    i18n::text_with("gui.conflict.heading", &values)
}

pub fn body<'a>(view: &ConflictView, apply_to_rest: bool, palette: &Palette) -> Element<'a, Message> {
    let (existing_size, existing_modified) = existing_text(view.existing);
    let (new_size, new_modified) = new_text(view);
    let mut content = column![
        body_text(heading(view), palette),
        row![
            label("", palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)),
            label(tr("Existing"), palette.fg_dim).width(Length::Fixed(COLUMN_WIDTH)),
            label(tr("New"), palette.fg_dim).width(Length::Fixed(COLUMN_WIDTH)),
        ],
        line(&tr("Size"), existing_size, new_size, palette),
        line(&tr("Modified"), existing_modified, new_modified, palette),
    ]
    .spacing(XS);
    if let Some(partial) = partial_text(view) {
        content = content.push(label(partial, palette.fg_muted));
    }
    let toggle = checkbox(apply_to_rest)
        .label(apply_text())
        .on_toggle(|_| Message::ConflictApplyToRestToggled)
        .text_size(13.0)
        .style(crate::view::checkbox::style(palette));
    content.push(toggle).spacing(SM).into()
}

pub fn buttons<'a>(view: &ConflictView, palette: &Palette) -> Element<'a, Message> {
    let mut line = row![
        button(&tr("Overwrite"), Message::ConflictAnswered(Some(Resolution::Overwrite)), palette),
        button(&tr("Skip"), Message::ConflictAnswered(Some(Resolution::Skip)), palette),
        button(&tr("Rename"), Message::ConflictAnswered(Some(Resolution::Rename)), palette),
    ]
    .spacing(SM)
    .align_y(alignment::Vertical::Center);
    if view.can_resume() {
        line = line.push(button(&tr("Resume"), Message::ConflictAnswered(Some(Resolution::Resume)), palette));
    }
    line.push(button(&tr("Cancel batch"), Message::ConflictAnswered(None), palette)).into()
}

#[cfg(test)]
mod tests;

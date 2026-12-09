use crate::view::spacing::{SM, XS};
use chrono::Local;
use iced::widget::{checkbox, column, row, space};
use iced::{Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::transfer::conflicts::Resolution;
use porthmos_core::transfer::plan::ExistingFile;
use porthmos_ui::card::{card, heading as card_heading};

use super::{body_text, button, primary_button};
use crate::app::Message;
use crate::conflicts::ConflictView;
use crate::theme::Palette;
use crate::view::{format, label};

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

fn side<'a>(title: String, size: String, modified: String, palette: &Palette) -> Element<'a, Message> {
    let facts = column![label(size, palette.fg), label(modified, palette.fg_muted)].spacing(XS);
    card(card_heading(title, palette), Some(facts.into()), palette)
}

pub fn heading(view: &ConflictView) -> String {
    let (index, total) = ((view.index + 1).to_string(), view.total.to_string());
    let values = [("name", view.file_name.as_str()), ("index", &index), ("total", &total)];
    i18n::text_with("gui.conflict.heading", &values)
}

pub fn body<'a>(view: &ConflictView, apply_to_rest: bool, palette: &Palette) -> Element<'a, Message> {
    let (existing_size, existing_modified) = existing_text(view.existing);
    let (new_size, new_modified) = new_text(view);
    let files = row![
        side(tr("Existing"), existing_size, existing_modified, palette),
        side(tr("New"), new_size, new_modified, palette),
    ]
    .spacing(SM);
    let mut content = column![body_text(heading(view), palette), files].spacing(XS);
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
    let answer = |resolution| Message::ConflictAnswered(Some(resolution));
    let mut line = row![
        button(&tr("Cancel batch"), Message::ConflictAnswered(None), palette),
        space().width(Length::Fill),
        button(&tr("Rename"), answer(Resolution::Rename), palette),
    ]
    .spacing(SM)
    .align_y(alignment::Vertical::Center);
    if view.can_resume() {
        line = line.push(button(&tr("Resume"), answer(Resolution::Resume), palette));
    }
    line.push(button(&tr("Overwrite"), answer(Resolution::Overwrite), palette))
        .push(primary_button(&tr("Skip"), answer(Resolution::Skip), palette))
        .into()
}

#[cfg(test)]
mod tests;

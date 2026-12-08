use iced::widget::{column, row, text_input};
use iced::{Element, Length, alignment};
use porthmos_core::i18n::label as tr;
use porthmos_core::{Passphrase, i18n};
use porthmos_ui::SANS;

use super::super::{label, wrapped_label};
use crate::app::{App, Message};
use crate::keys_view::{DraftProblem, ImportChange, ImportDraft, problem_text};
use crate::theme::Palette;
use crate::view::text_fit::fit;

const LABEL_WIDTH: f32 = 130.0;
const GAP: f32 = 8.0;
const PATH_CELLS: usize = 60;

pub fn title() -> String {
    tr("Import SSH key")
}

pub fn accept_title() -> String {
    tr("Import")
}

pub fn note_key(draft: &ImportDraft) -> &'static str {
    if draft.is_putty() { "gui.keys.note_import_putty" } else { "gui.keys.note_import_openssh" }
}

fn line<'a>(name: String, body: Element<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    row![label(name, palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), body]
        .spacing(GAP)
        .align_y(alignment::Vertical::Center)
        .into()
}

pub fn body<'a>(draft: &ImportDraft, problem: Option<&DraftProblem>, palette: &Palette) -> Element<'a, Message> {
    let name = text_input(&tr("Name"), &draft.name)
        .style(crate::view::input::style(palette))
        .id(App::dialog_input_id())
        .on_input(|typed| Message::KeyImportDraftChanged(ImportChange::Name(typed)))
        .on_submit(Message::ModalAccepted)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill);
    let passphrase = text_input(&tr("Only for protected PuTTY keys"), draft.passphrase.as_str())
        .style(crate::view::input::style(palette))
        .on_input(|typed| Message::KeyImportDraftChanged(ImportChange::Passphrase(Passphrase::new(typed))))
        .on_submit(Message::ModalAccepted)
        .secure(true)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill);
    let shown = fit(&draft.path.display().to_string(), PATH_CELLS);
    let mut form = column![
        line(tr("File"), label(shown, palette.fg_bright).into(), palette),
        line(tr("File name"), name.into(), palette),
        line(tr("Passphrase"), passphrase.into(), palette),
    ]
    .spacing(GAP);
    form = form.push(wrapped_label(i18n::text(note_key(draft)), palette.fg_dim));
    if let Some(problem) = problem {
        form = form.push(label(problem_text(problem), palette.err));
    }
    form.into()
}

#[cfg(test)]
mod tests;

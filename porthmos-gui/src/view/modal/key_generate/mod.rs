use iced::widget::{column, row, text_input};
use iced::{Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{KeyKind, Passphrase};
use porthmos_ui::SANS;

use super::super::button::{Look, text_button};
use super::super::{label, wrapped_label};
use crate::app::{App, Message};
use crate::keys_view::{DraftChange, DraftProblem, KeyDraft, kind_label, problem_text};
use crate::theme::Palette;

const LABEL_WIDTH: f32 = 130.0;
const GAP: f32 = 8.0;
const KINDS: [KeyKind; 3] = [KeyKind::Ed25519, KeyKind::Rsa3072, KeyKind::Rsa4096];

pub fn title() -> String {
    tr("Generate SSH key")
}

pub fn accept_title() -> String {
    tr("Generate")
}

pub fn note_key(draft: &KeyDraft) -> &'static str {
    if draft.encrypted() { "gui.keys.note_encrypted" } else { "gui.keys.note_plain" }
}

fn line<'a>(name: String, body: Element<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    row![label(name, palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), body]
        .spacing(GAP)
        .align_y(alignment::Vertical::Center)
        .into()
}

fn input<'a>(
    placeholder: &str, value: &str, change: impl Fn(String) -> DraftChange + 'a, palette: &Palette,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .style(crate::view::input::style(palette))
        .on_input(move |typed| Message::KeyDraftChanged(change(typed)))
        .on_submit(Message::ModalAccepted)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill)
}

fn kind_buttons<'a>(draft: &KeyDraft, palette: &Palette) -> Element<'a, Message> {
    let mut buttons = row![].spacing(GAP);
    for kind in KINDS {
        let look = if draft.kind == kind { Look::Chosen } else { Look::Normal };
        buttons = buttons.push(text_button(
            &kind_label(kind),
            Some(Message::KeyDraftChanged(DraftChange::Kind(kind))),
            look,
            palette,
        ));
    }
    buttons.into()
}

pub fn body<'a>(draft: &KeyDraft, problem: Option<&DraftProblem>, palette: &Palette) -> Element<'a, Message> {
    let name = input(&tr("Name"), &draft.name, DraftChange::Name, palette).id(App::dialog_input_id());
    let passphrase = input(
        &tr("Optional"),
        draft.passphrase.as_str(),
        |typed| DraftChange::Passphrase(Passphrase::new(typed)),
        palette,
    )
    .secure(true);
    let confirm =
        input(&tr("Optional"), draft.confirm.as_str(), |typed| DraftChange::Confirm(Passphrase::new(typed)), palette)
            .secure(true);
    let mut form = column![
        line(tr("File name"), name.into(), palette),
        line(tr("Type"), kind_buttons(draft, palette), palette),
        line(tr("Comment"), input(&tr("Optional"), &draft.comment, DraftChange::Comment, palette).into(), palette),
        line(tr("Passphrase"), passphrase.into(), palette),
        line(tr("Repeat passphrase"), confirm.into(), palette),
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

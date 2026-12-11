use iced::widget::{column, row, text_input};
use iced::{Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{SnippetProblem, snippet_problem_text};
use porthmos_ui::SANS;

use super::super::{label, wrapped_label};
use crate::app::{App, Message};
use crate::snippet_form::{DraftChange, SnippetDraft};
use crate::theme::Palette;

const LABEL_WIDTH: f32 = 110.0;
const GAP: f32 = 8.0;

pub fn title(draft: &SnippetDraft) -> String {
    if draft.original.is_some() { tr("Edit snippet") } else { tr("New snippet") }
}

pub fn accept_title(draft: &SnippetDraft) -> String {
    if draft.original.is_some() { tr("Save") } else { tr("Create") }
}

fn input<'a>(
    placeholder: &str, value: &str, change: impl Fn(String) -> DraftChange + 'a, palette: &Palette,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .style(crate::view::input::style(palette))
        .on_input(move |typed| Message::SnippetDraftChanged(change(typed)))
        .on_submit(Message::ModalAccepted)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill)
}

fn line<'a>(name: String, body: Element<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    row![label(name, palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), body]
        .spacing(GAP)
        .align_y(alignment::Vertical::Center)
        .into()
}

pub fn body<'a>(draft: &SnippetDraft, problem: Option<SnippetProblem>, palette: &Palette) -> Element<'a, Message> {
    let name = input(&tr("Name"), &draft.name, DraftChange::Name, palette).id(App::dialog_input_id());
    let mut form = column![
        line(tr("Name"), name.into(), palette),
        line(tr("Folder"), input(&tr("Optional"), &draft.folder, DraftChange::Folder, palette).into(), palette),
        line(
            tr("Tags"),
            input(&tr("Separated by commas"), &draft.tags_text, DraftChange::Tags, palette).into(),
            palette
        ),
        line(
            tr("Description"),
            input(&tr("Optional"), &draft.description, DraftChange::Description, palette).into(),
            palette
        ),
        line(tr("Command"), input("df -h {{path}}", &draft.command, DraftChange::Command, palette).into(), palette),
    ]
    .spacing(GAP);
    for variable in draft.variables() {
        let value = draft.defaults.get(&variable).cloned().unwrap_or_default();
        let name = variable.clone();
        let default =
            input(&tr("Default value"), &value, move |typed| DraftChange::Default(name.clone(), typed), palette);
        form = form.push(line(variable, default.into(), palette));
    }
    form = form.push(wrapped_label(i18n::text("gui.snippets.stored_plainly"), palette.fg_dim));
    if let Some(problem) = problem {
        form = form.push(label(snippet_problem_text(problem), palette.err));
    }
    form.into()
}

#[cfg(test)]
mod tests;

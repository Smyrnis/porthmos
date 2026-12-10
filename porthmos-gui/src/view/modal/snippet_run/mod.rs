use iced::widget::{checkbox, column, container, row, scrollable, text_input};
use iced::{Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_ui::SANS;

use super::super::button::{Look, text_button};
use super::super::{bold_label, label, wrapped_label};
use crate::app::{App, Message};
use crate::snippets_view::{RunDialog, TargetInfo, TargetMode};
use crate::theme::Palette;

const LABEL_WIDTH: f32 = 110.0;
const GAP: f32 = 8.0;
const HALF_GAP: f32 = GAP / 2.0;
const PICKER_HEIGHT: f32 = 180.0;

pub fn title(dialog: &RunDialog) -> String {
    i18n::text_with("gui.snippets.run_title", &[("name", &dialog.snippet.name)])
}

pub fn run_title(count: usize) -> String {
    i18n::plural("gui.snippets.run_on", count)
}

pub fn targets_text(dialog: &RunDialog) -> String {
    let count = dialog.chosen().len();
    let mut text = i18n::plural("gui.snippets.targets", count);
    let connect = dialog.connect_count();
    if connect > 0 {
        text.push_str(" \u{b7} ");
        text.push_str(&i18n::plural("gui.snippets.will_connect", connect));
    }
    let skipped = dialog.unsupported_count();
    if skipped > 0 {
        text.push_str(" \u{b7} ");
        text.push_str(&i18n::plural("gui.snippets.cannot_run", skipped));
    }
    text
}

pub fn target_note(target: &TargetInfo) -> Option<String> {
    if !target.runs_commands {
        Some(tr("can't run commands"))
    } else if !target.connected {
        Some(tr("will connect"))
    } else {
        None
    }
}

fn line<'a>(name: String, body: Element<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    row![label(name, palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), body]
        .spacing(GAP)
        .align_y(alignment::Vertical::Center)
        .into()
}

fn variable_line<'a>(dialog: &RunDialog, name: &str, first: bool, palette: &Palette) -> Element<'a, Message> {
    let value = dialog.prompt.values.get(name).cloned().unwrap_or_default();
    let owned = name.to_string();
    let mut input = text_input(&tr("Value"), &value)
        .style(crate::view::input::style(palette))
        .on_input(move |typed| Message::SnippetValueChanged(owned.clone(), typed))
        .on_submit(Message::ModalAccepted)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill);
    if first {
        input = input.id(App::dialog_input_id());
    }
    line(name.to_string(), input.into(), palette)
}

fn mode_buttons<'a>(dialog: &RunDialog, palette: &Palette) -> Element<'a, Message> {
    let current = dialog.choice.mode();
    let choice = |title: String, mode: TargetMode| {
        let look = if current == mode { Look::Chosen } else { Look::Normal };
        text_button(&title, Some(Message::SnippetTargetModeChanged(mode)), look, palette)
    };
    row![
        choice(tr("All"), TargetMode::All),
        choice(tr("Connected"), TargetMode::Connected),
        choice(tr("Chosen"), TargetMode::Chosen)
    ]
    .spacing(GAP)
    .into()
}

fn picker<'a>(dialog: &RunDialog, palette: &Palette) -> Element<'a, Message> {
    let mut list = column![].spacing(GAP);
    for target in &dialog.targets {
        let note = target_note(target).map(|note| format!("  ({note})")).unwrap_or_default();
        let name = target.name.clone();
        list = list.push(
            checkbox(dialog.is_chosen(&target.name))
                .label(format!("{}{note}", target.name))
                .text_size(13.0)
                .on_toggle(move |_| Message::SnippetTargetToggled(name.clone()))
                .style(crate::view::checkbox::style(palette)),
        );
    }
    column![
        mode_buttons(dialog, palette),
        scrollable(list).style(crate::view::scroll::style(palette)).height(Length::Fixed(PICKER_HEIGHT)),
    ]
    .spacing(GAP)
    .into()
}

pub fn body<'a>(dialog: &RunDialog, palette: &Palette) -> Element<'a, Message> {
    let mut form = column![].spacing(GAP);
    for (index, name) in dialog.prompt.names.iter().enumerate() {
        form = form.push(variable_line(dialog, name, index == 0, palette));
    }
    let toggle_title = format!("{} {}", targets_text(dialog), if dialog.picker_open { "\u{25b4}" } else { "\u{25be}" });
    let toggle = text_button(&toggle_title, Some(Message::SnippetPickerToggled), Look::Normal, palette);
    form = form.push(line(tr("Run on"), toggle, palette));
    if dialog.picker_open {
        form = form.push(picker(dialog, palette));
    }
    let shown = dialog.command().unwrap_or_else(|_| dialog.snippet.command.clone());
    form = form.push(
        column![label(tr("Command"), palette.fg_dim), container(bold_label(shown, palette.fg_bright))]
            .spacing(HALF_GAP),
    );
    if let Some(blocked) = dialog.blocked() {
        form = form.push(wrapped_label(blocked.text(), palette.paused));
    }
    form.into()
}

pub fn buttons<'a>(dialog: &RunDialog, palette: &Palette) -> Element<'a, Message> {
    let count = dialog.chosen().len();
    let runnable = dialog.blocked().is_none() && dialog.command().is_ok();
    let run = text_button(&run_title(count), runnable.then_some(Message::ModalAccepted), Look::Primary, palette);
    let send = text_button(
        &tr("Send to terminal"),
        (runnable && dialog.send_target().is_some()).then_some(Message::SnippetSendRequested),
        Look::Normal,
        palette,
    );
    let cancel = text_button(&tr("Cancel"), Some(Message::ModalDeclined), Look::Normal, palette);
    row![run, send, cancel].spacing(GAP).into()
}

#[cfg(test)]
mod tests;

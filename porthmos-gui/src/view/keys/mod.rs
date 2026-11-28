use iced::widget::{column, container, pick_list, row, scrollable, space};
use iced::{Alignment, Color, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{AuthorizedEntry, KeyPrivateState, LocalKey};

use super::button::{Look, compact_button, text_button};
use super::text_fit::fit;
use super::{bold_label, hairline_across, label};
use crate::app::{App, Message};
use crate::keys_view::{ServerKeys, ServerList};
use crate::theme::Palette;
use crate::view::spacing::{MD, SM};

const ROW_HEIGHT: f32 = 28.0;
const NAME_WIDTH: f32 = 160.0;
const NAME_CELLS: usize = 20;
const ALGORITHM_WIDTH: f32 = 110.0;
const FINGERPRINT_CELLS: usize = 52;
const COMMENT_WIDTH: f32 = 180.0;
const COMMENT_CELLS: usize = 24;
const STATE_WIDTH: f32 = 150.0;
const OPTIONS_WIDTH: f32 = 220.0;
const OPTIONS_CELLS: usize = 30;
const LIST_PORTION: u16 = 3;
const SERVER_PORTION: u16 = 2;
const PICKER_WIDTH: f32 = 220.0;

pub fn private_note(state: KeyPrivateState) -> String {
    match state {
        KeyPrivateState::Plain => tr("no passphrase"),
        KeyPrivateState::Encrypted => tr("passphrase"),
        KeyPrivateState::Missing => tr("no private file"),
        KeyPrivateState::OtherFormat => tr("other format"),
    }
}

pub fn private_color(state: KeyPrivateState, palette: &Palette) -> Color {
    match state {
        KeyPrivateState::Encrypted => palette.ok,
        KeyPrivateState::Plain => palette.fg_muted,
        KeyPrivateState::Missing | KeyPrivateState::OtherFormat => palette.fg_dim,
    }
}

fn key_row<'a>(key: &'a LocalKey, palette: &Palette) -> Element<'a, Message> {
    let mut line = row![
        container(bold_label(fit(&key.name, NAME_CELLS), palette.fg_bright)).width(Length::Fixed(NAME_WIDTH)),
        container(label(fit(&key.info.algorithm, NAME_CELLS), palette.fg_muted)).width(Length::Fixed(ALGORITHM_WIDTH)),
        container(label(fit(&key.info.fingerprint, FINGERPRINT_CELLS), palette.fg_dim)).width(Length::Fill),
        container(label(fit(&key.info.comment, COMMENT_CELLS), palette.fg_muted)).width(Length::Fixed(COMMENT_WIDTH)),
        container(label(private_note(key.private), private_color(key.private, palette)))
            .width(Length::Fixed(STATE_WIDTH)),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    line = line
        .push(compact_button(&tr("Copy public key"), Some(Message::KeyCopyPublic(key.name.clone())), palette))
        .push(compact_button(
            &tr("Install on server\u{2026}"),
            Some(Message::KeyInstallRequested(key.name.clone())),
            palette,
        ))
        .push(compact_button(
            &tr("Use for connection\u{2026}"),
            (key.private != KeyPrivateState::Missing).then(|| Message::KeyUseRequested(key.name.clone())),
            palette,
        ));
    container(line)
        .padding([0.0, MD])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

fn local_list<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.keys();
    if state.keys.is_empty() {
        let text = if state.loaded { i18n::text("gui.keys.empty") } else { i18n::text("gui.keys.loading") };
        return container(label(text, palette.fg_dim))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into();
    }
    let mut rows = column![];
    for key in &state.keys {
        rows = rows.push(key_row(key, palette));
    }
    scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill).into()
}

fn entry_row<'a>(entry: &'a AuthorizedEntry, palette: &Palette) -> Element<'a, Message> {
    let line = row![
        container(label(fit(&entry.algorithm, NAME_CELLS), palette.fg_muted)).width(Length::Fixed(ALGORITHM_WIDTH)),
        container(label(fit(&entry.fingerprint, FINGERPRINT_CELLS), palette.fg_dim)).width(Length::Fill),
        container(label(fit(&entry.comment, COMMENT_CELLS), palette.fg)).width(Length::Fixed(COMMENT_WIDTH)),
        container(label(fit(&entry.options, OPTIONS_CELLS), palette.fg_dim)).width(Length::Fixed(OPTIONS_WIDTH)),
        compact_button(&tr("Remove"), Some(Message::KeyRemoveRequested(entry.fingerprint.clone())), palette),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    container(line)
        .padding([0.0, MD])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

fn server_body<'a>(server: &'a ServerKeys, palette: &Palette) -> Element<'a, Message> {
    let message = match &server.list {
        ServerList::Loading => Some((i18n::text("gui.keys.loading_server"), palette.fg_dim)),
        ServerList::Failed(message) => Some((message.to_string(), palette.err)),
        ServerList::Loaded(rows) if rows.is_empty() => {
            Some((i18n::text_with("gui.keys.server_empty", &[("name", &server.connection)]), palette.fg_dim))
        }
        ServerList::Loaded(_) => None,
    };
    if let Some((text, color)) = message {
        return container(label(text, color))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into();
    }
    let ServerList::Loaded(entries) = &server.list else {
        return space().into();
    };
    let mut rows = column![];
    for entry in entries {
        rows = rows.push(entry_row(entry, palette));
    }
    scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill).into()
}

fn server_panel<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let connections = app.command_connections();
    let chosen = app.keys().server.as_ref().map(|server| server.connection.clone());
    let picker = pick_list(connections, chosen, Message::KeyServerChosen)
        .placeholder(tr("Choose a connection"))
        .text_size(13.0)
        .padding([6.0, 8.0])
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette))
        .width(Length::Fixed(PICKER_WIDTH));
    let mut header =
        row![bold_label(tr("Keys on the server"), palette.fg_bright), picker].spacing(MD).align_y(Alignment::Center);
    header = header.push(space().width(Length::Fill));
    if app.keys().server.is_some() {
        header = header.push(compact_button(&tr("Refresh"), Some(Message::KeyServerRefreshRequested), palette));
    }
    let body: Element<Message> = match &app.keys().server {
        Some(server) => server_body(server, palette),
        None => container(label(i18n::text("gui.keys.server_hint"), palette.fg_dim))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into(),
    };
    column![hairline_across(palette), container(header).padding([SM, MD]).width(Length::Fill), body].into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let generating = app.keys().generating;
    let title = if generating { tr("Generating\u{2026}") } else { tr("Generate key\u{2026}") };
    let generate = text_button(&title, (!generating).then_some(Message::KeyGenerateRequested), Look::Primary, palette);
    let import = text_button(&tr("Import key\u{2026}"), Some(Message::KeyImportRequested), Look::Normal, palette);
    let refresh = text_button(&tr("Refresh"), Some(Message::KeysViewSelected), Look::Normal, palette);
    let top =
        container(row![generate, import, refresh, space().width(Length::Fill)].spacing(SM).align_y(Alignment::Center))
            .padding([SM, MD])
            .width(Length::Fill);
    column![
        top,
        container(local_list(app, palette)).height(Length::FillPortion(LIST_PORTION)),
        container(server_panel(app, palette)).height(Length::FillPortion(SERVER_PORTION)),
    ]
    .into()
}

#[cfg(test)]
mod tests;

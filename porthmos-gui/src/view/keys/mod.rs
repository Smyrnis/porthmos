use iced::widget::text::Wrapping;
use iced::widget::{column, container, pick_list, row, scrollable, space, tooltip};
use iced::{Alignment, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{AuthorizedEntry, KeyPrivateState, LocalKey};
use porthmos_ui::size;
use porthmos_ui::table::{column_header, table_row};

use super::button::{Look, compact_button, hinted, hinted_if, icon_button, text_button};
use super::text_fit::fit;
use super::{bold_label, hairline_across, label};
use crate::app::{App, Message};
use crate::icons::Icon;
use crate::keys_view::{ServerKeys, ServerList};
use crate::theme::Palette;
use crate::view::spacing::{MD, SM, TIGHT, XXS};

const NAME_CELLS: usize = 20;
const COMMENT_CELLS: usize = 22;
const OPTIONS_CELLS: usize = 18;
const NAME_WIDTH: f32 = 150.0;
const TYPE_WIDTH: f32 = 104.0;
const PROTECTION_WIDTH: f32 = 112.0;
const COMMENT_WIDTH: f32 = 160.0;
const MATCH_WIDTH: f32 = 112.0;
const OPTIONS_WIDTH: f32 = 140.0;
const KEY_ACTIONS_WIDTH: f32 = 80.0;
const REMOVE_WIDTH: f32 = 28.0;
const ACTION_ICON: f32 = 14.0;
const COMMENT_FROM: f32 = 1100.0;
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

pub fn shows_comment(width: f32) -> bool {
    width >= COMMENT_FROM
}

pub fn matching_key<'a>(keys: &'a [LocalKey], fingerprint: &str) -> Option<&'a str> {
    keys.iter().find(|key| key.info.fingerprint == fingerprint).map(|key| key.name.as_str())
}

fn cell<'a>(content: impl Into<Element<'a, Message>>, width: impl Into<Length>) -> Element<'a, Message> {
    container(content).width(width).clip(true).into()
}

fn text_cell<'a>(text: String, width: impl Into<Length>, color: Color) -> Element<'a, Message> {
    cell(label(text, color).wrapping(Wrapping::None), width)
}

fn fingerprint_cell<'a>(fingerprint: &str, palette: &Palette) -> Element<'a, Message> {
    let shown = text_cell(fingerprint.to_string(), Length::Fill, palette.fg_dim);
    hinted(shown, fingerprint.to_string(), tooltip::Position::Top, palette)
}

fn action<'a>(icon: Icon, hint: String, press: Option<Message>, palette: &Palette) -> Element<'a, Message> {
    let button = icon_button(icon, ACTION_ICON, size::CONTROL_SMALL, false, press, palette);
    hinted(button, hint, tooltip::Position::Top, palette)
}

fn line<'a>(cells: Vec<Element<'a, Message>>) -> iced::widget::Row<'a, Message> {
    iced::widget::Row::with_children(cells).spacing(SM).align_y(Alignment::Center)
}

fn local_head<'a>(comment: bool, palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    let mut cells = vec![
        text_cell(tr("Name"), NAME_WIDTH, dim),
        text_cell(tr("Type"), TYPE_WIDTH, dim),
        text_cell(tr("Fingerprint"), Length::Fill, dim),
        text_cell(tr("Protection"), PROTECTION_WIDTH, dim),
    ];
    if comment {
        cells.push(text_cell(tr("Comment"), COMMENT_WIDTH, dim));
    }
    cells.push(space().width(KEY_ACTIONS_WIDTH).into());
    column_header(line(cells), palette)
}

fn key_row<'a>(key: &'a LocalKey, comment: bool, palette: &Palette) -> Element<'a, Message> {
    let install = Message::KeyInstallRequested(key.name.clone());
    let usable = key.private != KeyPrivateState::Missing;
    let use_it = usable.then(|| Message::KeyUseRequested(key.name.clone()));
    let actions = row![
        action(Icon::Copy, tr("Copy public key"), Some(Message::KeyCopyPublic(key.name.clone())), palette),
        action(Icon::Upload, tr("Install on server\u{2026}"), Some(install), palette),
        action(Icon::Link, tr("Use for connection\u{2026}"), use_it, palette),
    ]
    .spacing(XXS);
    let name = cell(bold_label(fit(&key.name, NAME_CELLS), palette.fg_bright), NAME_WIDTH);
    let mut cells = vec![
        name,
        text_cell(fit(&key.info.algorithm, NAME_CELLS), TYPE_WIDTH, palette.fg_muted),
        fingerprint_cell(&key.info.fingerprint, palette),
        text_cell(private_note(key.private), PROTECTION_WIDTH, private_color(key.private, palette)),
    ];
    if comment {
        cells.push(text_cell(fit(&key.info.comment, COMMENT_CELLS), COMMENT_WIDTH, palette.fg_muted));
    }
    cells.push(cell(actions, KEY_ACTIONS_WIDTH));
    table_row(line(cells), false, palette).into()
}

fn local_list<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.keys();
    if state.keys.is_empty() {
        let text = if state.loaded { i18n::text("gui.keys.empty") } else { i18n::text("gui.keys.loading") };
        return centered(text, palette.fg_dim);
    }
    let comment = shows_comment(app.frame().workspace.width);
    let mut rows = column![];
    for key in &state.keys {
        rows = rows.push(key_row(key, comment, palette));
    }
    column![local_head(comment, palette), listed(rows, palette)].into()
}

fn centered<'a>(text: String, color: Color) -> Element<'a, Message> {
    container(label(text, color))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

fn listed<'a>(rows: iced::widget::Column<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    scrollable(container(rows).padding([0.0, MD]))
        .style(super::scroll::style(palette))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn server_head<'a>(options: bool, palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    let mut cells = vec![
        text_cell(tr("Comment"), COMMENT_WIDTH, dim),
        text_cell(tr("Type"), TYPE_WIDTH, dim),
        text_cell(tr("Fingerprint"), Length::Fill, dim),
        text_cell(tr("Matches"), MATCH_WIDTH, dim),
    ];
    if options {
        cells.push(text_cell(tr("Options"), OPTIONS_WIDTH, dim));
    }
    cells.push(space().width(REMOVE_WIDTH).into());
    column_header(line(cells), palette)
}

fn entry_row<'a>(
    entry: &'a AuthorizedEntry, local: &[LocalKey], options: bool, palette: &Palette,
) -> Element<'a, Message> {
    let matches = matching_key(local, &entry.fingerprint).map_or_else(|| "\u{2014}".to_string(), str::to_string);
    let remove = Message::KeyRemoveRequested(entry.fingerprint.clone());
    let mut cells = vec![
        text_cell(fit(&entry.comment, COMMENT_CELLS), COMMENT_WIDTH, palette.fg),
        text_cell(fit(&entry.algorithm, NAME_CELLS), TYPE_WIDTH, palette.fg_muted),
        fingerprint_cell(&entry.fingerprint, palette),
        text_cell(fit(&matches, NAME_CELLS), MATCH_WIDTH, palette.fg_muted),
    ];
    if options {
        let short = fit(&entry.options, OPTIONS_CELLS);
        let hint = (short != entry.options).then(|| entry.options.clone());
        let shown = text_cell(short, OPTIONS_WIDTH, palette.fg_dim);
        cells.push(hinted_if(shown, hint, tooltip::Position::Top, palette));
    }
    cells.push(cell(action(Icon::Delete, tr("Remove"), Some(remove), palette), REMOVE_WIDTH));
    table_row(line(cells), false, palette).into()
}

fn server_body<'a>(server: &'a ServerKeys, local: &[LocalKey], palette: &Palette) -> Element<'a, Message> {
    let message = match &server.list {
        ServerList::Loading => Some((i18n::text("gui.keys.loading_server"), palette.fg_dim)),
        ServerList::Failed(message) => Some((message.to_string(), palette.err)),
        ServerList::Loaded(rows) if rows.is_empty() => {
            Some((i18n::text_with("gui.keys.server_empty", &[("name", &server.connection)]), palette.fg_dim))
        }
        ServerList::Loaded(_) => None,
    };
    if let Some((text, color)) = message {
        return centered(text, color);
    }
    let ServerList::Loaded(entries) = &server.list else {
        return space().into();
    };
    let options = entries.iter().any(|entry| !entry.options.is_empty());
    let mut rows = column![];
    for entry in entries {
        rows = rows.push(entry_row(entry, local, options, palette));
    }
    column![server_head(options, palette), listed(rows, palette)].into()
}

fn server_panel<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let connections = app.command_connections();
    let chosen = app.keys().server.as_ref().map(|server| server.connection.clone());
    let picker = pick_list(connections, chosen, Message::KeyServerChosen)
        .placeholder(tr("Choose a connection"))
        .text_size(13.0)
        .padding([TIGHT, SM])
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
        Some(server) => server_body(server, &app.keys().keys, palette),
        None => centered(i18n::text("gui.keys.server_hint"), palette.fg_dim),
    };
    column![hairline_across(palette), container(header).padding([SM, MD + SM]).width(Length::Fill), body].into()
}

pub fn controls(app: &App) -> Vec<Element<'_, Message>> {
    let palette = app.palette();
    let generating = app.keys().generating;
    let title = if generating { tr("Generating\u{2026}") } else { tr("Generate key\u{2026}") };
    vec![
        text_button(&tr("Refresh"), Some(Message::KeysViewSelected), Look::Normal, palette),
        text_button(&tr("Import key\u{2026}"), Some(Message::KeyImportRequested), Look::Normal, palette),
        text_button(&title, (!generating).then_some(Message::KeyGenerateRequested), Look::Primary, palette),
    ]
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let heading = container(bold_label(tr("On this computer"), palette.fg_bright)).padding([SM, MD + SM]);
    column![
        heading,
        container(local_list(app, palette)).height(Length::FillPortion(LIST_PORTION)),
        container(server_panel(app, palette)).height(Length::FillPortion(SERVER_PORTION)),
    ]
    .into()
}

#[cfg(test)]
mod tests;

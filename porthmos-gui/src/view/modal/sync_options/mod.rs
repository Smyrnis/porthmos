use crate::view::spacing::{MD, SM};
use iced::widget::{column, row};
use iced::{Element, Length};
use porthmos_core::i18n::label as tr;
use porthmos_core::sync::{SyncBy, SyncDirection};

use super::super::button::{Look, text_button};
use super::super::label;
use crate::app::{Message, SyncChoice};
use crate::theme::Palette;

const LABEL_WIDTH: f32 = 110.0;

fn choice<'a>(title: &str, chosen: bool, picked: SyncChoice, palette: &Palette) -> Element<'a, Message> {
    let look = if chosen { Look::Chosen } else { Look::Normal };
    text_button(title, Some(Message::SyncOptionChosen(picked)), look, palette)
}

fn line<'a>(name: &str, choices: Element<'a, Message>, palette: &Palette) -> Element<'a, Message> {
    row![label(name.to_string(), palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), choices]
        .spacing(SM)
        .align_y(iced::alignment::Vertical::Top)
        .into()
}

fn beside<'a>(choices: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    row(choices).spacing(SM).into()
}

fn stacked<'a>(choices: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    column(choices).spacing(SM).into()
}

fn direction_titles(offer_both: bool) -> Vec<(String, SyncDirection)> {
    let mut titles = vec![
        (tr("Local \u{2192} Remote"), SyncDirection::LocalToRemote),
        (tr("Remote \u{2192} Local"), SyncDirection::RemoteToLocal),
    ];
    if offer_both {
        titles.push((tr("Both (the newer file wins)"), SyncDirection::Both));
    }
    titles
}

pub fn with_folders<'a>(
    local: &str, remote: &str, options: Element<'a, Message>, palette: &Palette,
) -> Element<'a, Message> {
    column![
        line(&tr("This computer"), label(local.to_string(), palette.fg).into(), palette),
        line(&tr("Remote folder"), label(remote.to_string(), palette.fg).into(), palette),
        options,
    ]
    .spacing(MD)
    .into()
}

pub fn body<'a>(
    direction: SyncDirection, by: SyncBy, subfolders: bool, mirror: bool, offer_both: bool, error: &Option<String>,
    palette: &Palette,
) -> Element<'a, Message> {
    let directions: Vec<_> = direction_titles(offer_both)
        .into_iter()
        .map(|(title, value)| choice(&title, direction == value, SyncChoice::Direction(value), palette))
        .collect();
    let comparisons = vec![
        choice(&tr("Modification time"), by == SyncBy::Time, SyncChoice::By(SyncBy::Time), palette),
        choice(&tr("Size"), by == SyncBy::Size, SyncChoice::By(SyncBy::Size), palette),
    ];
    let folders = vec![
        choice(&tr("Included"), subfolders, SyncChoice::Subfolders(true), palette),
        choice(&tr("Not included"), !subfolders, SyncChoice::Subfolders(false), palette),
    ];
    let mirroring = vec![
        choice(&tr("Off"), !mirror, SyncChoice::Mirror(false), palette),
        choice(&tr("Delete files missing from the source"), mirror, SyncChoice::Mirror(true), palette),
    ];
    let mut content = column![
        line(&tr("Direction"), stacked(directions), palette),
        line(&tr("Compare by"), beside(comparisons), palette),
        line(&tr("Subfolders"), beside(folders), palette),
        line(&tr("Mirror"), beside(mirroring), palette),
    ]
    .spacing(MD);
    if !offer_both {
        content = content
            .push(label(tr("Both isn't offered: this connection can't keep modification times"), palette.fg_dim));
    }
    if let Some(error) = error {
        content = content.push(label(error.clone(), palette.err));
    }
    content.into()
}

#[cfg(test)]
mod tests;

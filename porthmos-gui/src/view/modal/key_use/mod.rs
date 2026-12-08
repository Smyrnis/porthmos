use crate::view::spacing::{SM, TIGHT};
use iced::widget::{column, pick_list};
use iced::{Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;

use super::super::button::{Look, text_button};
use super::super::{label, wrapped_label};
use crate::app::Message;
use crate::keys_view::InstallDialog;
use crate::theme::Palette;

const GAP: f32 = 8.0;

pub fn title(dialog: &InstallDialog) -> String {
    i18n::text_with("gui.keys.use_title", &[("name", &dialog.key.name)])
}

pub fn accept_title() -> String {
    tr("Use key")
}

pub fn body<'a>(dialog: &InstallDialog, palette: &Palette) -> Element<'a, Message> {
    let picker = pick_list(dialog.targets.clone(), dialog.chosen.clone(), Message::KeyUseTargetChosen)
        .placeholder(tr("Choose a connection"))
        .text_size(13.0)
        .padding([TIGHT, SM])
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette))
        .width(Length::Fill);
    let clear = text_button(
        &tr("Stop using a chosen key"),
        dialog.can_install().then_some(Message::KeyIdentityCleared),
        Look::Normal,
        palette,
    );
    column![
        wrapped_label(i18n::text("gui.keys.use_note"), palette.fg),
        picker,
        label(dialog.key.private_path.display().to_string(), palette.fg_dim),
        clear,
    ]
    .spacing(GAP)
    .into()
}

#[cfg(test)]
mod tests;

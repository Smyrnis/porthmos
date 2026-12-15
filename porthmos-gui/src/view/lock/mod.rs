//! The screen shown while the app is locked: it replaces the whole window, so no content is drawn.

use iced::widget::{column, container, text_input};
use iced::{Element, Length};
use porthmos_core::i18n::label as tr;
use porthmos_ui::SANS;
use porthmos_ui::card::{card, heading};

use super::button::{Look, text_button};
use super::spacing::SM;
use super::{filled, wrapped_label};
use crate::app::{App, Message};

const CARD_WIDTH: f32 = 360.0;

pub fn screen(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let state = app.lock_state();
    let input = text_input(&tr("PIN or password"), &state.typed)
        .id(App::lock_input_id())
        .secure(true)
        .style(crate::view::input::style(palette))
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .on_input(Message::LockTyped)
        .on_submit(Message::LockSubmitted);
    let press = (!state.typed.is_empty() && !state.checking).then_some(Message::LockSubmitted);
    let mut body = column![
        wrapped_label(
            tr("Enter your PIN or password to continue. Your connections and files stay as they were."),
            palette.fg_dim
        ),
        input,
    ]
    .spacing(SM);
    if let Some(error) = &state.error {
        body = body.push(wrapped_label(error.clone(), palette.err));
    }
    body = body.push(text_button(&tr("Unlock"), press, Look::Primary, palette));
    let panel = card(heading(tr("Porthmos is locked"), palette), Some(body.into()), palette);
    container(container(panel).width(Length::Fixed(CARD_WIDTH)))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(filled(palette.window))
        .into()
}

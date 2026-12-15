//! The app lock in the window: what is typed, what the lock says, and what is kept from the sessions while it is on.

use std::time::Instant;

use iced::widget::{Id, operation};
use iced::{Task, event};
use porthmos_core::app_lock::{self, AppLock, LockSettings, Unlock, Verifier};
use porthmos_core::config::file_edit::Edit;
use porthmos_core::i18n;
use porthmos_core::secrets::Secrets;

use super::{App, Message};
use crate::settings_view::SettingsMessage;

const TICK: std::time::Duration = std::time::Duration::from_secs(5);

/// What checking a typed passphrase against the stored verifier found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Right,
    Wrong,
    /// The verifier could not be read from the keyring (or is damaged): nothing was compared.
    Unreadable,
}

pub struct LockState {
    lock: AppLock,
    secrets: Secrets,
    pub typed: String,
    pub new_secret: String,
    pub error: Option<String>,
    pub checking: bool,
}

impl LockState {
    pub fn new(settings: LockSettings) -> Self {
        Self {
            lock: AppLock::new(settings, Instant::now()),
            secrets: Secrets::native(),
            typed: String::new(),
            new_secret: String::new(),
            error: None,
            checking: false,
        }
    }
}

async fn check(secrets: Secrets, typed: String) -> Check {
    match secrets.lookup(app_lock::ACCOUNT, true).await.and_then(|text| Verifier::parse(&text)) {
        Some(verifier) if verifier.matches(&typed) => Check::Right,
        Some(_) => Check::Wrong,
        None => Check::Unreadable,
    }
}

impl App {
    pub fn locked(&self) -> bool {
        self.lock.lock.locked()
    }

    pub fn lock_state(&self) -> &LockState {
        &self.lock
    }

    pub fn lock_input_id() -> Id {
        Id::new("app-lock-input")
    }

    pub fn lock_new_secret_id() -> Id {
        Id::new("app-lock-new-secret")
    }

    pub(in crate::app) fn lock_focus(&self) -> Task<Message> {
        if self.locked() { operation::focus(App::lock_input_id()) } else { Task::none() }
    }

    /// Input that must not reach sessions, terminals or the panels while the window is locked.
    pub(in crate::app) fn lock_blocks(&self, message: &Message) -> bool {
        self.locked()
            && match message {
                Message::WindowKey(..) | Message::CapturedEscape(..) | Message::KeyPressed(_) | Message::Desktop(_) => {
                    true
                }
                Message::FromWindow(_, inner) => matches!(**inner, Message::Desktop(_)),
                _ => false,
            }
    }

    pub(in crate::app) fn lock_subscription(&self) -> iced::Subscription<Message> {
        if !self.lock.lock.enabled() || self.locked() {
            return iced::Subscription::none();
        }
        iced::Subscription::batch([
            iced::time::every(TICK).map(|_| Message::LockTick),
            event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { .. })
                | iced::Event::Mouse(
                    iced::mouse::Event::CursorMoved { .. }
                    | iced::mouse::Event::ButtonPressed(_)
                    | iced::mouse::Event::WheelScrolled { .. },
                ) => Some(Message::LockActivity),
                _ => None,
            }),
        ])
    }

    pub(in crate::app) fn lock_activity(&mut self) {
        self.lock.lock.input(Instant::now());
    }

    pub(in crate::app) fn lock_tick(&mut self) -> Task<Message> {
        if !self.lock.lock.tick(Instant::now()) {
            return Task::none();
        }
        self.lock.typed.clear();
        self.lock.error = None;
        self.lock_focus()
    }

    pub(in crate::app) fn lock_submitted(&mut self) -> Task<Message> {
        if self.lock.checking || self.lock.typed.is_empty() {
            return Task::none();
        }
        if let Some(left) = self.lock.lock.wait(Instant::now()) {
            self.lock.error = Some(wait_text(left));
            return Task::none();
        }
        self.lock.checking = true;
        let typed = std::mem::take(&mut self.lock.typed);
        Task::perform(check(self.lock.secrets.clone(), typed), Message::LockChecked)
    }

    pub(in crate::app) fn lock_checked(&mut self, found: Check) -> Task<Message> {
        self.lock.checking = false;
        let now = Instant::now();
        self.lock.error = match found {
            Check::Unreadable => Some(i18n::text("gui.lock.unreadable")),
            Check::Right | Check::Wrong => match self.lock.lock.answer(found == Check::Right, now) {
                Unlock::Opened => None,
                Unlock::Wrong => Some(self.lock.lock.wait(now).map_or_else(wrong_text, wait_text)),
                Unlock::Wait(left) => Some(wait_text(left)),
            },
        };
        if self.locked() { self.lock_focus() } else { Task::none() }
    }

    pub(in crate::app) fn lock_turn_on(&mut self) -> Task<Message> {
        if !app_lock::acceptable_secret(&self.lock.new_secret) {
            let min = app_lock::MIN_SECRET_CHARS.to_string();
            let text = i18n::text_with("gui.lock.too_short", &[("min", &min)]);
            self.show_settings_message(Some(SettingsMessage::Error(text)));
            return Task::none();
        }
        let verifier = Verifier::new(&std::mem::take(&mut self.lock.new_secret));
        let secrets = self.lock.secrets.clone();
        Task::perform(
            async move {
                match secrets.save(app_lock::ACCOUNT, verifier.text()).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(i18n::text("gui.lock.no_keyring")),
                    Err(cause) => Err(i18n::text_with("gui.lock.save_failed", &[("cause", &cause.to_string())])),
                }
            },
            Message::LockSaved,
        )
    }

    pub(in crate::app) fn lock_saved(&mut self, saved: Result<(), String>) {
        if let Err(text) = saved {
            self.show_settings_message(Some(SettingsMessage::Error(text)));
        } else if self.save_setting(Edit::SetLockEnabled(true)) {
            self.apply_lock_settings(LockSettings { enabled: true, ..self.gui_settings.lock });
        }
    }

    pub(in crate::app) fn lock_turn_off(&mut self) -> Task<Message> {
        if !self.save_setting(Edit::SetLockEnabled(false)) {
            return Task::none();
        }
        self.apply_lock_settings(LockSettings { enabled: false, ..self.gui_settings.lock });
        let secrets = self.lock.secrets.clone();
        // The verifier is removed with the lock; a failure only leaves an unused entry behind.
        Task::future(async move {
            if let Err(cause) = secrets.forget(app_lock::ACCOUNT, true).await {
                tracing::warn!("removing the app lock verifier from the keyring failed: {cause}");
            }
        })
        .discard()
    }

    pub(in crate::app) fn lock_minutes_chosen(&mut self, minutes: u64) {
        if self.save_setting(Edit::SetLockIdleMinutes(minutes)) {
            self.apply_lock_settings(LockSettings { idle_minutes: minutes, ..self.gui_settings.lock });
        }
    }

    fn apply_lock_settings(&mut self, settings: LockSettings) {
        self.gui_settings.lock = settings;
        self.lock.lock.configure(settings, Instant::now());
        self.lock.new_secret.clear();
        self.show_settings_message(Some(SettingsMessage::Note(i18n::text("gui.lock.saved"))));
    }

    pub(in crate::app) fn start_lock(&mut self, settings: LockSettings) {
        self.lock = LockState::new(settings);
    }
}

fn wrong_text() -> String {
    i18n::text("gui.lock.wrong")
}

fn wait_text(left: std::time::Duration) -> String {
    i18n::text_with("gui.lock.wait", &[("seconds", &left.as_secs().max(1).to_string())])
}

#[cfg(test)]
mod tests;

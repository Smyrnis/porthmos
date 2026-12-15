use iced::keyboard::{Key, Modifiers};
use porthmos_core::LockSettings;

use super::Check;
use crate::app::Message;
use crate::settings_view::{GuiSettings, SettingsMessage};
use crate::shortcuts::KeyPress;
use crate::testing::Harness;

fn locked_harness() -> Harness {
    let lock = LockSettings { enabled: true, idle_minutes: 30 };
    Harness::with_gui_settings(GuiSettings { lock, ..GuiSettings::default() })
}

fn key(harness: &Harness) -> Message {
    let key = Key::Character("a".into());
    Message::WindowKey(
        harness.main_id(),
        KeyPress { key: key.clone(), modified_key: key, modifiers: Modifiers::empty(), text: Some("a".into()) },
    )
}

fn config_text(harness: &Harness) -> String {
    std::fs::read_to_string(harness.scratch().join("config.toml")).unwrap_or_default()
}

#[test]
fn the_app_starts_locked_only_when_the_lock_is_on() {
    assert!(locked_harness().app.locked());
    assert!(!Harness::new().app.locked());
}

#[test]
fn while_locked_keys_and_dropped_files_are_kept_from_the_app() {
    let harness = locked_harness();
    let dropped = crate::native::DesktopEvent::Left;

    assert!(harness.app.lock_blocks(&key(&harness)));
    assert!(harness.app.lock_blocks(&Message::Desktop(dropped.clone())));
    assert!(harness.app.lock_blocks(&Message::FromWindow(harness.main_id(), Box::new(Message::Desktop(dropped)))));
    assert!(!harness.app.lock_blocks(&Message::LockTyped(String::new())));
    assert!(!Harness::new().app.lock_blocks(&key(&harness)));
}

#[test]
fn a_wrong_passphrase_keeps_it_locked_and_says_so() {
    let mut harness = locked_harness();

    harness.press(Message::LockChecked(Check::Wrong));

    assert!(harness.app.locked());
    assert_eq!(harness.app.lock_state().error.as_deref(), Some("Wrong PIN or password."));
}

#[test]
fn the_third_wrong_passphrase_holds_back_the_next_try() {
    let mut harness = locked_harness();
    for _ in 0..3 {
        harness.press(Message::LockChecked(Check::Wrong));
    }
    harness.press(Message::LockTyped("anything".into()));
    harness.press(Message::LockSubmitted);

    assert!(harness.app.locked());
    assert!(!harness.app.lock_state().checking, "no check starts while held back");
    let error = harness.app.lock_state().error.clone().unwrap();
    assert!(error.starts_with("Too many wrong tries. Try again in "), "{error}");
}

#[test]
fn the_right_passphrase_opens_the_app() {
    let mut harness = locked_harness();
    harness.press(Message::LockChecked(Check::Wrong));

    harness.press(Message::LockChecked(Check::Right));

    assert!(!harness.app.locked());
    assert_eq!(harness.app.lock_state().error, None);
}

#[test]
fn an_unreadable_verifier_never_opens_the_app_and_does_not_count_as_a_wrong_try() {
    let mut harness = locked_harness();
    for _ in 0..5 {
        harness.press(Message::LockChecked(Check::Unreadable));
    }
    harness.press(Message::LockChecked(Check::Right));

    assert!(!harness.app.locked(), "the first right answer still opens it: no hold-back was built up");
    let mut harness = locked_harness();
    harness.press(Message::LockChecked(Check::Unreadable));
    assert!(harness.app.locked());
    assert!(harness.app.lock_state().error.as_deref().unwrap().contains("keyring"));
}

#[test]
fn submitting_nothing_checks_nothing() {
    let mut harness = locked_harness();

    harness.press(Message::LockSubmitted);

    assert!(!harness.app.lock_state().checking);
}

#[test]
fn submitting_takes_the_typed_text_out_of_the_field() {
    let mut harness = locked_harness();
    harness.press(Message::LockTyped("secret".into()));

    harness.press(Message::LockSubmitted);

    assert!(harness.app.lock_state().checking);
    assert_eq!(harness.app.lock_state().typed, "");
}

#[test]
fn a_short_new_passphrase_is_refused_and_nothing_is_saved() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(crate::shortcuts::Action::Settings));
    harness.press(Message::LockNewTyped("123".into()));

    harness.press(Message::LockTurnOnPressed);

    assert!(!harness.app.gui_settings().lock.enabled);
    assert_eq!(config_text(&harness), "");
    let message = harness.app.settings_state().unwrap().message.clone();
    assert_eq!(message, Some(SettingsMessage::Error("Use at least 4 characters.".into())));
}

#[test]
fn a_saved_passphrase_turns_the_lock_on_without_locking_the_open_window() {
    let mut harness = Harness::new();

    harness.press(Message::LockSaved(Ok(())));

    assert!(harness.app.gui_settings().lock.enabled);
    assert!(!harness.app.locked());
    assert_eq!(config_text(&harness), "[lock]\nenabled = true\n");
}

#[test]
fn a_passphrase_that_could_not_be_saved_leaves_the_lock_off() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(crate::shortcuts::Action::Settings));

    harness.press(Message::LockSaved(Err("no keyring".into())));

    assert!(!harness.app.gui_settings().lock.enabled);
    assert_eq!(config_text(&harness), "");
}

#[test]
fn turning_the_lock_off_and_changing_the_time_are_written_to_the_file() {
    let mut harness = locked_harness();
    harness.press(Message::LockChecked(Check::Right));

    harness.press(Message::LockMinutesChosen(60));
    harness.press(Message::LockTurnOffPressed);

    assert_eq!(config_text(&harness), "[lock]\nidle_minutes = 60\nenabled = false\n");
    assert!(!harness.app.gui_settings().lock.enabled);
    assert_eq!(harness.app.gui_settings().lock.idle_minutes, 60);
}

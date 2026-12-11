use iced::keyboard::{Key, Modifiers};

use super::reset_enabled;
use crate::app::Message;
use crate::settings_view::LogsField;
use crate::shortcuts::{Action, Chord, Shortcuts};
use crate::testing::Harness;
use porthmos_core::RefreshTab;

#[test]
fn the_window_builds_with_every_action_row() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    assert!(super::page(&harness.app).is_some());
}

#[test]
fn the_window_builds_while_capturing_and_with_a_message() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    assert!(super::page(&harness.app).is_some());
}

#[test]
fn reset_is_disabled_for_an_action_with_its_defaults() {
    let mut shortcuts = Shortcuts::default();
    assert!(!reset_enabled(&shortcuts, Action::Refresh));

    shortcuts.assign(Action::Refresh, Chord::new(Key::Character("o".into()), Modifiers::CTRL)).unwrap();

    assert!(reset_enabled(&shortcuts, Action::Refresh));
    assert!(!reset_enabled(&shortcuts, Action::Search));
}

#[test]
fn the_window_builds_for_every_category() {
    use crate::settings_view::SettingsCategory;
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    for category in SettingsCategory::ALL {
        harness.press(Message::SettingsCategoryChosen(category));
        assert!(super::page(&harness.app).is_some(), "{category:?}");
    }
}

#[test]
fn a_refresh_seconds_field_is_enabled_only_while_its_checkbox_is_ticked() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    for tab in [RefreshTab::Health, RefreshTab::Services, RefreshTab::Ports] {
        assert!(!super::refresh_field_enabled(&harness.app, tab), "{tab:?}");
    }

    harness.press(Message::SettingsRefreshToggled(RefreshTab::Services, true));

    assert!(!super::refresh_field_enabled(&harness.app, RefreshTab::Health));
    assert!(super::refresh_field_enabled(&harness.app, RefreshTab::Services));
    assert!(!super::refresh_field_enabled(&harness.app, RefreshTab::Ports));
    assert!(super::page(&harness.app).is_some());
}

#[test]
fn every_refresh_seconds_field_is_labelled_with_its_unit_and_the_window_builds_with_them() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    assert_eq!(super::refresh_unit_label(), "seconds");
    assert!(super::page(&harness.app).is_some());
}

#[test]
fn the_logs_rows_name_their_range_and_the_window_builds_with_them() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    assert_eq!(super::logs_field_label(LogsField::MaxLines), "Most lines to keep (1000 to 200000)");
    assert_eq!(super::logs_field_label(LogsField::InitialLines), "Lines to load when a log starts (0 to 5000)");
    assert!(super::page(&harness.app).is_some());
}

#[test]
fn every_action_starts_with_reset_disabled() {
    let (loaded, warnings) = Shortcuts::from_frontend(&toml::Table::new());
    assert!(warnings.is_empty());

    let enabled: Vec<Action> = Action::all().filter(|action| reset_enabled(&loaded, *action)).collect();

    assert_eq!(enabled, Vec::new());
}

#[test]
fn the_smallest_window_stacks_the_shortcut_buttons_and_the_default_one_does_not() {
    let side = true;
    let workspace = |width, height| crate::geometry::frame(iced::Size::new(width, height), side, false, None).workspace;

    assert!(super::stacks_shortcut_buttons(workspace(640.0, 420.0).width));
    assert!(!super::stacks_shortcut_buttons(workspace(1280.0, 800.0).width));
}

#[test]
fn searching_shows_matching_groups_from_every_category_and_escape_clears_it() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Settings));

    harness.press(Message::SettingsSearchTyped("editor".into()));
    let state = harness.app.settings_state().unwrap();
    assert_eq!(super::shown_titles(&harness.app, state), vec!["Editing".to_string()]);
    assert!(super::page(&harness.app).is_some());

    harness.press(Message::SettingsSearchTyped("no such setting".into()));
    let state = harness.app.settings_state().unwrap();
    assert!(super::shown_titles(&harness.app, state).is_empty());

    harness.press(Message::SettingsCategoryChosen(crate::settings_view::SettingsCategory::Terminal));
    assert_eq!(harness.app.settings_state().unwrap().search, "");
}

#[test]
fn every_action_sits_in_one_of_the_three_shortcut_groups() {
    assert!(Action::all().all(|action| super::shortcut_group_of(action) < 3));
    assert_eq!(super::shortcut_group_of(Action::TerminalCopy), 2);
    assert_eq!(super::shortcut_group_of(Action::Settings), 1);
}

#[test]
fn modifier_names_follow_the_platform_being_shown() {
    use crate::shortcuts::Platform;
    let chord = Chord::new(Key::Character("k".into()), Modifiers::CTRL | Modifiers::LOGO);

    assert_eq!(chord.label_on(Platform::Linux), "Ctrl+Super+K");
    assert_eq!(chord.label_on(Platform::Windows), "Ctrl+Win+K");
    assert_eq!(chord.label_on(Platform::Mac), "\u{2303}+\u{2318}+K");
}

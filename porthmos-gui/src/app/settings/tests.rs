use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use porthmos_core::{RefreshSetting, RefreshSettings, RefreshTab, UpdateMode};

use crate::settings_view::{GuiSettings, LogsField, SettingsMessage};
use crate::shortcuts::{Action, KeyPress};
use crate::testing::Harness;
use crate::view::rail::Rail;
use crate::workspace::Workspace;

use super::super::*;

const RESTART_NOTE: &str = "Saved. Takes effect the next time Porthmos starts.";
const APPLIED_NOTE: &str = "Saved.";

fn press(harness: &mut Harness, key: Key, modifiers: Modifiers) {
    let text = match &key {
        Key::Character(text) => Some(text.to_string()),
        _ => None,
    };
    let window = harness.main_id();
    harness.press(Message::WindowKey(window, KeyPress { key: key.clone(), modified_key: key, modifiers, text }));
}

fn named(harness: &mut Harness, key: Named) {
    press(harness, Key::Named(key), Modifiers::empty());
}

fn ctrl(harness: &mut Harness, character: &str) {
    press(harness, Key::Character(character.into()), Modifiers::CTRL);
}

fn open(harness: &mut Harness) {
    harness.press(Message::ActionRequested(Action::Settings));
    harness.sent();
}

fn state(harness: &Harness) -> &crate::settings_view::SettingsState {
    harness.app.settings_state().expect("the settings are open")
}

fn config_path(harness: &Harness) -> std::path::PathBuf {
    harness.scratch().join("config.toml")
}

fn config_text(harness: &Harness) -> String {
    std::fs::read_to_string(config_path(harness)).unwrap_or_default()
}

fn error_of(harness: &Harness) -> String {
    match &state(harness).message {
        Some(SettingsMessage::Error(text)) => text.clone(),
        other => panic!("expected an error, got {other:?}"),
    }
}

fn lookup(harness: &Harness, key: Key, modifiers: Modifiers) -> Option<Action> {
    harness.app.shortcuts().action_for(&key, modifiers)
}

fn character(text: &str) -> Key {
    Key::Character(text.into())
}

#[test]
fn the_toolbar_button_and_ctrl_comma_open_the_settings() {
    let mut harness = Harness::new();

    ctrl(&mut harness, ",");
    assert!(harness.app.settings_open());
    ctrl(&mut harness, ",");
    assert!(harness.app.tool().is_none());

    harness.press(Message::ActionRequested(Action::Settings));
    assert!(harness.app.settings_open());
    assert_eq!(state(&harness).capturing, None);
}

#[test]
fn settings_is_ignored_behind_a_modal() {
    let mut harness = Harness::new();
    named(&mut harness, Named::F7);

    ctrl(&mut harness, ",");
    harness.press(Message::ActionRequested(Action::Settings));

    assert!(harness.app.tool().is_none());
}

#[test]
fn opening_shows_the_saved_editor() {
    let settings = GuiSettings {
        command_rules: Default::default(),
        redaction: Default::default(),
        editor: Some("vi".to_string()),
        terminal: None,
        embedded_terminal: true,
        auto_upload: false,
        compare_limit_mib: 1,
        search_preview: false,
        search_max_depth: 16,
        search_max_results: 1000,
        update_mode: UpdateMode::Off,
        reopen: porthmos_core::ReopenMode::Off,
        reconnect: false,
        lock: porthmos_core::LockSettings::default(),
        refresh: Default::default(),
        logs: Default::default(),
        theme_base: porthmos_core::theme::ThemeBase::Dark,
        accent: None,
        text_size: 13,
        row_density: crate::settings_view::RowDensity::Regular,
        date_format: Default::default(),
        start_folder: Default::default(),
        terminal_font: None,
        code_font: None,
        language: None,
        agent_provider: porthmos_core::ProviderKind::Anthropic.into(),
        agent_model: String::new(),
        providers: Default::default(),
        policies: Default::default(),
    };
    let mut harness = Harness::with_gui_settings(settings);

    open(&mut harness);

    assert_eq!(state(&harness).editor_text, "vi");
    assert!(!harness.app.gui_settings().auto_upload);
}

#[test]
fn change_then_a_key_assigns_it_and_writes_gui_keys() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsChangePressed(Action::Refresh));
    assert_eq!(state(&harness).capturing, Some(Action::Refresh));
    ctrl(&mut harness, "o");

    assert_eq!(config_text(&harness), "[gui.keys]\nrefresh = \"ctrl+o\"\n");
    assert_eq!(lookup(&harness, character("o"), Modifiers::CTRL), Some(Action::Refresh));
    assert_eq!(lookup(&harness, character("r"), Modifiers::CTRL), None);
    assert_eq!(state(&harness).capturing, None);
    assert_eq!(state(&harness).message, None);
}

#[test]
fn change_refuses_a_reserved_chord_and_writes_nothing() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    press(&mut harness, Key::Named(Named::F4), Modifiers::ALT);

    assert!(error_of(&harness).contains("reserved"), "{}", error_of(&harness));
    assert!(!config_path(&harness).exists());
    assert_eq!(state(&harness).capturing, Some(Action::Refresh));
    assert_eq!(lookup(&harness, character("r"), Modifiers::CTRL), Some(Action::Refresh));
}

#[test]
fn change_refuses_a_used_chord_and_names_the_action() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    ctrl(&mut harness, "f");

    assert_eq!(error_of(&harness), "Already used by Search");
    assert!(!config_path(&harness).exists());
    assert_eq!(lookup(&harness, character("f"), Modifiers::CTRL), Some(Action::Search));
    assert_eq!(state(&harness).capturing, Some(Action::Refresh));
}

#[test]
fn a_refusal_clears_when_the_next_key_is_accepted() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));
    ctrl(&mut harness, "f");

    ctrl(&mut harness, "o");

    assert_eq!(state(&harness).message, None);
    assert_eq!(state(&harness).capturing, None);
}

#[test]
fn escape_cancels_capture_and_a_second_escape_closes_the_overlay() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    named(&mut harness, Named::Escape);
    assert!(harness.app.settings_open());
    assert_eq!(state(&harness).capturing, None);
    assert!(!config_path(&harness).exists());

    named(&mut harness, Named::Escape);
    assert!(harness.app.tool().is_none());
}

#[test]
fn a_modifier_only_press_keeps_capturing() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    press(&mut harness, Key::Named(Named::Control), Modifiers::CTRL);
    press(&mut harness, Key::Named(Named::Shift), Modifiers::SHIFT);

    assert_eq!(state(&harness).capturing, Some(Action::Refresh));
    assert_eq!(state(&harness).message, None);
    assert!(!config_path(&harness).exists());
}

#[test]
fn reset_restores_the_defaults_and_removes_the_key() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));
    ctrl(&mut harness, "o");
    assert!(config_text(&harness).contains("refresh"));

    harness.press(Message::SettingsResetPressed(Action::Refresh));

    assert_eq!(config_text(&harness), "");
    assert_eq!(lookup(&harness, character("r"), Modifiers::CTRL), Some(Action::Refresh));
    assert_eq!(lookup(&harness, character("o"), Modifiers::CTRL), None);
}

#[cfg(unix)]
#[test]
fn a_failed_write_rolls_the_shortcut_back_and_shows_the_error() {
    use std::os::unix::fs::PermissionsExt;
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));
    let folder = harness.scratch().to_path_buf();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    let writable_anyway = std::fs::write(folder.join("probe"), b"").is_ok();

    ctrl(&mut harness, "o");

    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    if writable_anyway {
        return;
    }
    assert!(error_of(&harness).contains("config.toml"), "{}", error_of(&harness));
    assert_eq!(lookup(&harness, character("r"), Modifiers::CTRL), Some(Action::Refresh));
    assert_eq!(lookup(&harness, character("o"), Modifiers::CTRL), None);
    assert!(!config_path(&harness).exists());
}

#[test]
fn a_config_with_a_syntax_error_is_refused_and_untouched() {
    let mut harness = Harness::new();
    let broken = "[panel\nshow_hidden = true\n";
    std::fs::write(config_path(&harness), broken).unwrap();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    ctrl(&mut harness, "o");

    assert!(error_of(&harness).contains("syntax error"), "{}", error_of(&harness));
    assert_eq!(config_text(&harness), broken);
    assert_eq!(lookup(&harness, character("r"), Modifiers::CTRL), Some(Action::Refresh));
}

#[test]
fn the_editor_applies_on_enter_and_on_the_button_and_writes_edit_editor() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsEditorTyped("code --wait".to_string()));
    assert_eq!(config_text(&harness), "");
    harness.press(Message::SettingsEditorApplied);

    assert_eq!(config_text(&harness), "[edit]\neditor = \"code --wait\"\n");
    assert_eq!(harness.app.gui_settings().editor.as_deref(), Some("code --wait"));
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(RESTART_NOTE.to_string())));
}

#[test]
fn the_terminal_command_applies_and_writes_terminal_command() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsTerminalTyped("  kitty --single-instance ".to_string()));
    harness.press(Message::SettingsTerminalApplied);

    assert_eq!(config_text(&harness), "[terminal]\ncommand = \"kitty --single-instance\"\n");
    assert_eq!(harness.app.gui_settings().terminal.as_deref(), Some("kitty --single-instance"));
}

#[test]
fn a_blank_terminal_command_removes_the_key() {
    let mut harness =
        Harness::with_gui_settings(GuiSettings { terminal: Some("xterm".to_string()), ..GuiSettings::default() });
    std::fs::write(config_path(&harness), "[terminal]\ncommand = \"xterm\"\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsTerminalTyped("  ".to_string()));
    harness.press(Message::SettingsTerminalApplied);

    assert_eq!(config_text(&harness), "");
    assert_eq!(harness.app.gui_settings().terminal, None);
}

#[test]
fn a_saved_terminal_command_is_used_by_the_next_terminal_without_restarting() {
    let mut harness = Harness::new();
    harness.install_terminals(&["kitty", "xterm"]);
    open(&mut harness);
    harness.press(Message::SettingsTerminalTyped("kitty".to_string()));
    harness.press(Message::SettingsTerminalApplied);
    harness.launched();

    harness.feed(porthmos_core::Event::ShellReady {
        session: 3,
        invocation: porthmos_core::ShellInvocation {
            program: "ssh".into(),
            args: vec!["host".into()],
            env: Vec::new(),
        },
    });

    let jobs = harness.launched();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].spec.program, std::ffi::OsString::from("kitty"));
}

#[test]
fn applying_the_terminal_command_says_it_took_effect_at_once() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsTerminalTyped("kitty".to_string()));

    harness.press(Message::SettingsTerminalApplied);

    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
}

#[test]
fn the_compare_limit_field_starts_from_the_saved_value() {
    let mut harness = Harness::with_gui_settings(GuiSettings { compare_limit_mib: 5, ..GuiSettings::default() });
    open(&mut harness);

    assert_eq!(state(&harness).compare_limit_text, "5");
}

#[test]
fn typing_a_valid_compare_limit_and_applying_saves_it() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsCompareLimitTyped(" 8 ".to_string()));
    harness.press(Message::SettingsCompareLimitApplied);

    assert!(config_text(&harness).contains("compare_limit_mib = 8"), "{}", config_text(&harness));
    assert_eq!(harness.app.gui_settings().compare_limit_mib, 8);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(RESTART_NOTE.to_string())));
}

#[test]
fn the_limits_one_and_sixty_four_are_accepted() {
    for mib in [1, 64] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsCompareLimitTyped(mib.to_string()));
        harness.press(Message::SettingsCompareLimitApplied);

        assert_eq!(harness.app.gui_settings().compare_limit_mib, mib);
    }
}

#[test]
fn an_invalid_compare_limit_is_refused_with_a_message_and_not_saved() {
    for text in ["", "   ", "0", "65", "abc", "1.5", "-2"] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsCompareLimitTyped(text.to_string()));
        harness.press(Message::SettingsCompareLimitApplied);

        assert_eq!(error_of(&harness), "Enter a whole number from 1 to 64.", "{text:?}");
        assert_eq!(config_text(&harness), "", "{text:?}");
        assert_eq!(harness.app.gui_settings().compare_limit_mib, 1, "{text:?}");
    }
}

#[test]
fn a_blank_editor_removes_the_key() {
    let mut harness =
        Harness::with_gui_settings(GuiSettings { editor: Some("vi".to_string()), ..GuiSettings::default() });
    std::fs::write(config_path(&harness), "[edit]\neditor = \"vi\"\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsEditorTyped("   ".to_string()));
    harness.press(Message::SettingsEditorApplied);

    assert_eq!(config_text(&harness), "");
    assert_eq!(harness.app.gui_settings().editor, None);
}

#[test]
fn the_checkbox_writes_auto_upload() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsAutoUploadToggled(false));

    assert_eq!(config_text(&harness), "[edit]\nauto_upload = false\n");
    assert!(!harness.app.gui_settings().auto_upload);
}

#[test]
fn each_update_mode_choice_writes_update_mode() {
    for (mode, text) in [(UpdateMode::Notify, "notify"), (UpdateMode::Off, "off"), (UpdateMode::Auto, "auto")] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsUpdateModeChosen(mode));

        assert_eq!(config_text(&harness), format!("[update]\nmode = \"{text}\"\n"));
        assert_eq!(harness.app.gui_settings().update_mode, mode);
    }
}

#[test]
fn choosing_a_language_writes_it_and_remembers_it() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsLanguageChosen(Some("en".to_string())));

    assert_eq!(config_text(&harness), "[general]\nlanguage = \"en\"\n");
    assert_eq!(harness.app.gui_settings().language.as_deref(), Some("en"));
    assert_eq!(porthmos_core::i18n::language(), "en");
}

#[test]
fn choosing_automatic_writes_auto_and_forgets_the_language() {
    let mut harness =
        Harness::with_gui_settings(GuiSettings { language: Some("en".to_string()), ..GuiSettings::default() });
    open(&mut harness);

    harness.press(Message::SettingsLanguageChosen(None));

    assert_eq!(config_text(&harness), "[general]\nlanguage = \"auto\"\n");
    assert_eq!(harness.app.gui_settings().language, None);
}

#[test]
fn a_failed_language_save_keeps_the_old_language() {
    let mut harness = Harness::new();
    std::fs::write(config_path(&harness), "[panel\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsLanguageChosen(Some("en".to_string())));

    assert_eq!(harness.app.gui_settings().language, None);
    assert!(error_of(&harness).contains("syntax error"));
}

#[test]
fn a_language_that_is_not_offered_is_refused() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsLanguageChosen(Some("xx".to_string())));

    assert_eq!(config_text(&harness), "");
    assert_eq!(harness.app.gui_settings().language, None);
}

#[test]
fn the_language_choices_start_with_automatic_and_list_every_language() {
    let choices = App::language_choices();

    assert_eq!(choices.first().map(|(code, _)| code.clone()), Some(None));
    let codes: Vec<_> = choices.iter().filter_map(|(code, _)| code.clone()).collect();
    assert_eq!(codes, vec!["en".to_string(), "el".to_string()]);
    assert!(choices.iter().any(|(_, title)| title == "Ελληνικά"));
}

#[test]
fn a_failed_core_owned_save_keeps_the_old_value() {
    let mut harness = Harness::new();
    std::fs::write(config_path(&harness), "[panel\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsAutoUploadToggled(false));
    harness.press(Message::SettingsUpdateModeChosen(UpdateMode::Off));

    assert!(harness.app.gui_settings().auto_upload);
    assert_eq!(harness.app.gui_settings().update_mode, UpdateMode::Auto);
    assert!(error_of(&harness).contains("syntax error"));
}

#[test]
fn core_owned_changes_show_the_restart_note_and_shortcut_changes_do_not() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsUpdateModeChosen(UpdateMode::Notify));
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(RESTART_NOTE.to_string())));

    harness.press(Message::SettingsChangePressed(Action::Refresh));
    ctrl(&mut harness, "o");
    assert_eq!(state(&harness).message, None);
}

#[test]
fn typing_in_the_editor_field_does_not_fire_panel_shortcuts() {
    let mut harness = Harness::new();
    open(&mut harness);
    let cursor = harness.app.local().panel.cursor();

    for key in ["j", "k", "/", "e", "p", "a"] {
        press(&mut harness, Key::Character(key.into()), Modifiers::empty());
    }
    named(&mut harness, Named::Space);
    named(&mut harness, Named::Delete);
    named(&mut harness, Named::F7);
    named(&mut harness, Named::F5);
    named(&mut harness, Named::Enter);

    assert!(harness.app.settings_open());
    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.local().panel.cursor(), cursor);
    assert!(harness.sent().is_empty());
    assert!(!config_path(&harness).exists());
}

#[test]
fn the_palette_lists_settings_and_runs_it() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Palette));
    harness.press(Message::PaletteTyped(">settings".to_string()));

    named(&mut harness, Named::Enter);

    assert!(harness.app.settings_open());
}

#[test]
fn settings_can_be_rebound_by_name() {
    let defaults = crate::shortcuts::Shortcuts::default();

    assert_eq!(
        defaults.label_for(Action::Settings).as_deref(),
        Some(crate::shortcuts::platform_label("Ctrl+,").as_str())
    );
    assert_eq!(Action::Settings.name(), "settings");
}

#[test]
fn the_search_preview_checkbox_writes_the_setting_and_applies_it_at_once() {
    let mut harness = Harness::new();
    open(&mut harness);
    assert!(!harness.app.gui_settings().search_preview);

    harness.press(Message::SettingsSearchPreviewToggled(true));

    assert_eq!(config_text(&harness), "[search]\npreview = true\n");
    assert!(harness.app.gui_settings().search_preview);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
}

#[test]
fn a_failed_save_leaves_the_search_preview_setting_unchanged() {
    let mut harness = Harness::new();
    std::fs::write(config_path(&harness), "[search\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsSearchPreviewToggled(true));

    assert!(!harness.app.gui_settings().search_preview);
    assert!(matches!(state(&harness).message, Some(SettingsMessage::Error(_))));
}

#[test]
fn opening_the_settings_from_search_leaves_search() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Search));
    assert!(harness.app.search_state().is_some());

    open(&mut harness);

    assert!(harness.app.settings_open());
    assert!(harness.app.search_state().is_none());
}

#[test]
fn reopening_settings_starts_from_the_saved_values_not_the_old_draft() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsEditorTyped("half typed".to_string()));
    named(&mut harness, Named::Escape);

    open(&mut harness);

    assert_eq!(state(&harness).editor_text, "");
}

#[test]
fn file_keys_do_nothing_on_the_settings_page() {
    let mut harness = Harness::new();
    open(&mut harness);
    let cursor = harness.app.local().panel.cursor();
    harness.sent();

    named(&mut harness, Named::Delete);
    named(&mut harness, Named::F7);
    named(&mut harness, Named::F5);
    named(&mut harness, Named::Enter);

    assert!(harness.app.settings_open());
    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.local().panel.cursor(), cursor);
    assert!(harness.sent().is_empty());
}

#[test]
fn settings_are_not_opened_while_a_modal_is_up() {
    let mut harness = Harness::new();
    harness.app.modals.push(crate::modal::Modal::Info { title: "t".to_string(), body: "b".to_string() });

    let units = harness.app.open_settings().units();

    assert_eq!(units, 0);
    assert!(!harness.app.settings_open());
}

#[test]
fn the_reopen_choice_writes_the_setting_tells_core_and_applies_at_once() {
    use porthmos_core::ReopenMode;
    for (mode, name) in [(ReopenMode::Ask, "ask"), (ReopenMode::Auto, "auto"), (ReopenMode::Off, "off")] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsReopenChosen(mode));

        assert_eq!(config_text(&harness), format!("[startup]\nreopen = \"{name}\"\n"));
        assert_eq!(harness.app.gui_settings().reopen, mode);
        assert!(harness.sent().contains(&porthmos_core::Command::SetReopenMode { mode }));
        assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
    }
}

#[test]
fn a_failed_save_leaves_the_reopen_choice_unchanged_and_tells_core_nothing() {
    use porthmos_core::ReopenMode;
    let mut harness = Harness::new();
    std::fs::write(config_path(&harness), "[startup\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsReopenChosen(ReopenMode::Auto));

    assert_eq!(harness.app.gui_settings().reopen, ReopenMode::Off);
    assert!(!harness.sent().iter().any(|command| matches!(command, porthmos_core::Command::SetReopenMode { .. })));
    assert!(matches!(state(&harness).message, Some(SettingsMessage::Error(_))));
}

#[test]
fn turning_reopening_off_withdraws_a_pending_offer() {
    use porthmos_core::{Event, ReopenMode};
    let mut harness = Harness::new();
    open(&mut harness);
    harness.feed(Event::ReopenOffer { names: vec!["prod".to_string()] });

    harness.press(Message::SettingsReopenChosen(ReopenMode::Off));

    assert!(harness.app.reopen_offer().is_empty());
}

#[test]
fn reopening_is_off_unless_the_user_chose_otherwise() {
    assert_eq!(GuiSettings::default().reopen, porthmos_core::ReopenMode::Off);
}

#[test]
fn reconnecting_is_off_until_the_user_turns_it_on() {
    let harness = Harness::new();

    assert!(!harness.app.gui_settings().reconnect);
}

#[test]
fn the_reconnect_checkbox_writes_the_setting_tells_core_and_applies_at_once() {
    for on in [true, false] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsReconnectToggled(on));

        assert_eq!(config_text(&harness), format!("[connection]\nreconnect = {on}\n"));
        assert_eq!(harness.app.gui_settings().reconnect, on);
        assert!(harness.sent().contains(&porthmos_core::Command::SetReconnect { enabled: on }));
        assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
    }
}

#[test]
fn a_failed_save_leaves_the_reconnect_setting_unchanged_and_tells_core_nothing() {
    let mut harness = Harness::new();
    std::fs::write(config_path(&harness), "[connection\n").unwrap();
    open(&mut harness);

    harness.press(Message::SettingsReconnectToggled(true));

    assert!(!harness.app.gui_settings().reconnect);
    assert!(!harness.sent().iter().any(|command| matches!(command, porthmos_core::Command::SetReconnect { .. })));
    assert!(matches!(state(&harness).message, Some(SettingsMessage::Error(_))));
}

mod theme_base {
    use porthmos_core::theme::{ColorScheme, Rgb, ThemeBase};

    use super::*;

    fn theme_text(harness: &Harness) -> String {
        std::fs::read_to_string(harness.scratch().join("theme.toml")).unwrap_or_default()
    }

    #[test]
    fn choosing_a_base_writes_theme_toml_not_config_toml() {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert_eq!(theme_text(&harness), "base = \"light\"\n");
        assert_eq!(config_text(&harness), "");
        assert_eq!(harness.app.gui_settings().theme_base, ThemeBase::Light);
    }

    #[test]
    fn the_palette_changes_at_once_and_the_note_says_saved() {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        let light = ColorScheme::light();
        assert!(harness.app.palette().light);
        assert_eq!(
            harness.app.palette().bg,
            crate::theme::palette_for(&crate::theme::ThemeSettings::default().with_scheme(light)).bg
        );
        assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
    }

    #[test]
    fn going_back_to_dark_restores_the_dark_palette() {
        let mut harness = Harness::new();
        open(&mut harness);
        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        harness.press(Message::SettingsThemeChosen(ThemeBase::Dark));

        assert!(!harness.app.palette().light);
        assert_eq!(theme_text(&harness), "base = \"dark\"\n");
    }

    #[test]
    fn colours_the_user_wrote_in_theme_toml_survive_a_switch() {
        let mut harness = Harness::new();
        std::fs::write(harness.scratch().join("theme.toml"), "[colors]\nfg = \"#123456\"\n").unwrap();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::HighContrast));

        let kept = Rgb(0x12, 0x34, 0x56);
        assert_eq!(harness.app.palette().fg, iced::Color::from_rgb8(kept.0, kept.1, kept.2));
        assert!(theme_text(&harness).contains("fg = \"#123456\""));
    }

    #[test]
    fn the_accent_from_config_toml_is_applied_to_the_new_base() {
        let mut harness = Harness::new();
        harness.app.theme_accent = Some(Rgb(1, 2, 3));
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert_eq!(harness.app.palette().accent, iced::Color::from_rgb8(1, 2, 3));
    }

    #[test]
    fn a_failed_save_leaves_the_theme_and_the_choice_unchanged() {
        let mut harness = Harness::new();
        std::fs::create_dir(harness.scratch().join("theme.toml")).unwrap();
        open(&mut harness);
        let before = *harness.app.palette();

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert_eq!(*harness.app.palette(), before);
        assert_eq!(harness.app.gui_settings().theme_base, ThemeBase::System);
        assert!(error_of(&harness).contains("theme.toml"));
    }

    #[test]
    fn a_broken_theme_toml_is_reported_and_not_overwritten() {
        let mut harness = Harness::new();
        std::fs::write(harness.scratch().join("theme.toml"), "base = = =\n").unwrap();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert_eq!(theme_text(&harness), "base = = =\n");
        assert!(error_of(&harness).starts_with("theme.toml has a syntax error"));
        assert!(!harness.app.palette().light);
    }

    #[test]
    fn warnings_from_the_reloaded_file_are_shown_as_the_message() {
        let mut harness = Harness::new();
        std::fs::write(harness.scratch().join("theme.toml"), "[colors]\nbogus = \"#000000\"\n").unwrap();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        match &state(&harness).message {
            Some(SettingsMessage::Note(text)) => assert!(text.contains("bogus"), "{text}"),
            other => panic!("expected a note, got {other:?}"),
        }
        assert!(harness.app.palette().light);
    }

    #[test]
    fn choosing_a_theme_tells_core_nothing() {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert!(harness.sent().is_empty());
    }

    #[test]
    fn without_a_known_config_folder_the_choice_is_refused() {
        let mut harness = Harness::new();
        harness.app.config_file = None;
        open(&mut harness);

        harness.press(Message::SettingsThemeChosen(ThemeBase::Light));

        assert_eq!(error_of(&harness), "The location of the configuration file is unknown.");
        assert!(!harness.app.palette().light);
    }

    #[test]
    fn the_choices_list_every_base_with_a_title_in_order() {
        let titles: Vec<_> = App::theme_choices().iter().map(|(base, title)| (*base, title.clone())).collect();

        assert_eq!(
            titles,
            vec![
                (ThemeBase::System, "Match system".to_string()),
                (ThemeBase::Dark, "Dark".to_string()),
                (ThemeBase::Light, "Light".to_string()),
                (ThemeBase::HighContrast, "High contrast".to_string()),
            ]
        );
    }
}

mod categories {
    use super::*;
    use crate::settings_view::SettingsCategory;

    #[test]
    fn choosing_a_category_shows_it() {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Appearance));

        assert_eq!(state(&harness).category, SettingsCategory::Appearance);
    }

    #[test]
    fn choosing_a_category_clears_the_message_and_stops_a_shortcut_capture() {
        let mut harness = Harness::new();
        open(&mut harness);
        harness.press(Message::SettingsChangePressed(Action::Refresh));
        harness.press(Message::SettingsReconnectToggled(true));
        harness.sent();

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Terminal));

        assert_eq!(state(&harness).message, None);
        assert_eq!(state(&harness).capturing, None);
    }

    #[test]
    fn choosing_a_category_changes_no_setting_and_tells_core_nothing() {
        let mut harness = Harness::new();
        open(&mut harness);
        let before = harness.app.gui_settings().clone();

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Shortcuts));

        assert_eq!(*harness.app.gui_settings(), before);
        assert!(harness.sent().is_empty());
        assert_eq!(config_text(&harness), "");
    }

    #[test]
    fn reopening_the_settings_starts_on_the_first_category_again() {
        let mut harness = Harness::new();
        open(&mut harness);
        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Terminal));
        harness.press(Message::RailChosen(crate::view::rail::Rail::Files));

        open(&mut harness);

        assert_eq!(state(&harness).category, SettingsCategory::General);
    }

    #[test]
    fn a_category_message_with_the_settings_closed_does_nothing() {
        let mut harness = Harness::new();

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Terminal));

        assert!(harness.app.settings_state().is_none());
    }
}

#[test]
fn the_search_limit_fields_start_from_the_saved_values() {
    let mut harness = Harness::with_gui_settings(GuiSettings {
        search_max_depth: 4,
        search_max_results: 70,
        ..GuiSettings::default()
    });
    open(&mut harness);

    assert_eq!(state(&harness).search_depth_text, "4");
    assert_eq!(state(&harness).search_results_text, "70");
}

#[test]
fn applying_a_valid_search_depth_saves_it_and_asks_for_a_restart() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsSearchDepthTyped(" 9 ".to_string()));
    harness.press(Message::SettingsSearchDepthApplied);

    assert!(config_text(&harness).contains("max_depth = 9"), "{}", config_text(&harness));
    assert_eq!(harness.app.gui_settings().search_max_depth, 9);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(RESTART_NOTE.to_string())));
}

#[test]
fn applying_a_valid_search_result_count_saves_it_and_asks_for_a_restart() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsSearchResultsTyped("2500".to_string()));
    harness.press(Message::SettingsSearchResultsApplied);

    assert!(config_text(&harness).contains("max_results = 2500"), "{}", config_text(&harness));
    assert_eq!(harness.app.gui_settings().search_max_results, 2500);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(RESTART_NOTE.to_string())));
}

#[test]
fn an_invalid_search_depth_is_refused_with_a_message_and_not_saved() {
    for text in ["", "0", "65", "abc", "1.5", "-2"] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsSearchDepthTyped(text.to_string()));
        harness.press(Message::SettingsSearchDepthApplied);

        assert_eq!(error_of(&harness), "Enter a whole number from 1 to 64.", "{text:?}");
        assert_eq!(config_text(&harness), "", "{text:?}");
        assert_eq!(harness.app.gui_settings().search_max_depth, 16, "{text:?}");
    }
}

#[test]
fn an_invalid_search_result_count_is_refused_with_a_message_and_not_saved() {
    for text in ["", "9", "10001", "abc", "2.5", "-20"] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsSearchResultsTyped(text.to_string()));
        harness.press(Message::SettingsSearchResultsApplied);

        assert_eq!(error_of(&harness), "Enter a whole number from 10 to 10000.", "{text:?}");
        assert_eq!(config_text(&harness), "", "{text:?}");
        assert_eq!(harness.app.gui_settings().search_max_results, 1000, "{text:?}");
    }
}

#[test]
fn the_search_limit_messages_name_the_real_limits() {
    use porthmos_core::config::settings::{MAX_SEARCH_DEPTH, MAX_SEARCH_RESULTS, MIN_SEARCH_DEPTH, MIN_SEARCH_RESULTS};

    let depth = super::search_depth_text();
    let results = super::search_results_text();

    assert!(depth.contains(&MIN_SEARCH_DEPTH.to_string()) && depth.contains(&MAX_SEARCH_DEPTH.to_string()), "{depth}");
    assert!(
        results.contains(&MIN_SEARCH_RESULTS.to_string()) && results.contains(&MAX_SEARCH_RESULTS.to_string()),
        "{results}"
    );
}

#[test]
fn the_embedded_terminal_checkbox_writes_the_flag_and_updates_the_setting() {
    let mut harness = Harness::new();
    open(&mut harness);
    assert!(harness.app.gui_settings().embedded_terminal);

    harness.press(Message::SettingsEmbeddedTerminalToggled(false));

    assert_eq!(config_text(&harness), "[terminal]\nembedded = false\n");
    assert!(!harness.app.gui_settings().embedded_terminal);
}

#[test]
fn the_refresh_fields_start_from_the_saved_intervals() {
    let refresh =
        RefreshSettings { ports: RefreshSetting { auto: true, interval_seconds: 45 }, ..RefreshSettings::default() };
    let mut harness = Harness::with_gui_settings(GuiSettings { refresh, ..GuiSettings::default() });
    open(&mut harness);

    assert_eq!(state(&harness).refresh_text, ["10", "10", "45"]);
}

#[test]
fn toggling_a_tab_saves_only_that_tab_and_applies_without_a_restart_note() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsRefreshToggled(RefreshTab::Services, true));

    assert_eq!(config_text(&harness), "[refresh.services]\nauto = true\n");
    let refresh = harness.app.gui_settings().refresh;
    assert!(refresh.services.auto);
    assert!(!refresh.health.auto && !refresh.ports.auto);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));

    harness.press(Message::SettingsRefreshToggled(RefreshTab::Services, false));

    assert!(!harness.app.gui_settings().refresh.services.auto);
}

#[test]
fn applying_a_valid_interval_saves_only_that_tab_without_a_restart_note() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsRefreshTyped(RefreshTab::Ports, " 90 ".to_string()));
    harness.press(Message::SettingsRefreshApplied(RefreshTab::Ports));

    assert_eq!(config_text(&harness), "[refresh.ports]\ninterval_seconds = 90\n");
    let refresh = harness.app.gui_settings().refresh;
    assert_eq!(refresh.ports.interval_seconds, 90);
    assert_eq!((refresh.health.interval_seconds, refresh.services.interval_seconds), (10, 10));
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));
}

#[test]
fn typing_an_interval_edits_only_that_tabs_field() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsRefreshTyped(RefreshTab::Health, "7".to_string()));

    assert_eq!(state(&harness).refresh_text, ["7", "10", "10"]);
}

#[test]
fn an_invalid_interval_shows_the_error_and_saves_nothing() {
    for text in ["", "1", "301", "abc", "-3"] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsRefreshTyped(RefreshTab::Health, text.to_string()));
        harness.press(Message::SettingsRefreshApplied(RefreshTab::Health));

        assert_eq!(error_of(&harness), "Enter a whole number from 2 to 300.", "{text:?}");
        assert_eq!(config_text(&harness), "", "{text:?}");
        assert_eq!(harness.app.gui_settings().refresh.health.interval_seconds, 10, "{text:?}");
    }
}

#[test]
fn a_refresh_tick_is_accepted() {
    let mut harness = Harness::new();
    harness.sent();

    harness.press(Message::RefreshTick(RefreshTab::Health));

    assert!(harness.sent().is_empty());
}

#[test]
fn applying_a_valid_logs_number_saves_only_that_key_and_applies_at_once() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsLogsTyped(LogsField::MaxLines, " 50000 ".to_string()));
    harness.press(Message::SettingsLogsApplied(LogsField::MaxLines));

    assert_eq!(config_text(&harness), "[logs]\nmax_lines = 50000\n");
    let logs = harness.app.gui_settings().logs;
    assert_eq!(logs.max_lines, 50000);
    assert_eq!(logs.initial_lines, 500);
    assert_eq!(state(&harness).message, Some(SettingsMessage::Note(APPLIED_NOTE.to_string())));

    harness.press(Message::SettingsLogsTyped(LogsField::InitialLines, "0".to_string()));
    harness.press(Message::SettingsLogsApplied(LogsField::InitialLines));

    assert_eq!(harness.app.gui_settings().logs.initial_lines, 0);
    assert!(config_text(&harness).contains("initial_lines = 0"));
}

#[test]
fn typing_a_logs_number_edits_only_that_field() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsLogsTyped(LogsField::InitialLines, "12".to_string()));

    assert_eq!(state(&harness).logs_initial_text, "12");
    assert_eq!(state(&harness).logs_max_text, "20000");
}

#[test]
fn an_out_of_range_logs_number_shows_the_range_and_saves_nothing() {
    for (field, text, range) in [
        (LogsField::MaxLines, "999", "Enter a whole number from 1000 to 200000."),
        (LogsField::MaxLines, "200001", "Enter a whole number from 1000 to 200000."),
        (LogsField::MaxLines, "abc", "Enter a whole number from 1000 to 200000."),
        (LogsField::InitialLines, "5001", "Enter a whole number from 0 to 5000."),
        (LogsField::InitialLines, "-1", "Enter a whole number from 0 to 5000."),
        (LogsField::InitialLines, "", "Enter a whole number from 0 to 5000."),
    ] {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsLogsTyped(field, text.to_string()));
        harness.press(Message::SettingsLogsApplied(field));

        assert_eq!(error_of(&harness), range, "{text:?}");
        assert_eq!(config_text(&harness), "", "{text:?}");
        assert_eq!(harness.app.gui_settings().logs, porthmos_core::LogsSettings::default(), "{text:?}");
    }
}

mod agent {
    use porthmos_core::{Command, Locality, ModelInfo, ProviderKind, ProviderStatus, SignInUrl};

    use super::*;
    use crate::dialogs::Typed;
    use crate::settings_view::ModelList;
    use crate::settings_view::SettingsCategory;
    use crate::view::settings::{ChatGptState, CopilotState, KeyState, copilot_state_text};

    const SENTINEL: &str = "sk-test-SENTINEL";
    const CLAUDE: ProviderKind = ProviderKind::Anthropic;
    const OPENAI: ProviderKind = ProviderKind::OpenAi;

    fn on_the_agent_page() -> Harness {
        let mut harness = Harness::new();
        open(&mut harness);
        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Agent));
        harness.sent();
        harness
    }

    fn status(provider: ProviderKind, configured: bool) -> ProviderStatus {
        let (has_key, model, locality) = (configured, String::new(), Locality::Cloud);
        ProviderStatus { provider: provider.into(), configured, has_key, model, locality }
    }

    fn type_key(harness: &mut Harness, provider: ProviderKind, text: &str) {
        harness.press(Message::SettingsAgentKeyTyped(provider.into(), Typed::new(text.to_string())));
    }

    fn typed_key(harness: &Harness, provider: ProviderKind) -> String {
        assert!(state(harness).agent_key.as_str().is_empty() || state(harness).agent_viewed == provider.into());
        state(harness).agent_key.as_str().to_string()
    }

    #[test]
    fn opening_the_agent_category_lists_providers_and_nothing_else_does() {
        let mut harness = Harness::new();
        open(&mut harness);
        for category in SettingsCategory::ALL {
            if category != SettingsCategory::Agent {
                harness.press(Message::SettingsCategoryChosen(category));
                assert!(harness.sent().is_empty(), "{category:?}");
            }
        }

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Agent));

        let asked: Vec<String> = harness
            .sent()
            .iter()
            .map(|command| match command {
                Command::ListProviders => "providers".to_string(),
                Command::ListModels { provider, .. } => provider.to_string(),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(asked, ["providers", "anthropic", "ollama", "lmstudio", "llamacpp"]);
    }

    fn models(ids: &[&str]) -> Vec<ModelInfo> {
        ids.iter().map(|id| ModelInfo { id: (*id).to_string(), ..ModelInfo::default() }).collect()
    }

    fn view(harness: &mut Harness, provider: ProviderKind) {
        harness.press(Message::SettingsAgentProviderChosen(provider.into()));
    }

    fn arrived(harness: &mut Harness, provider: ProviderKind, outcome: Result<Vec<ModelInfo>, porthmos_core::Message>) {
        let request = harness.app.agent_models_request(&provider.into());
        harness.feed(Event::Models { provider: provider.into(), request, outcome, needs_key: false });
    }

    #[test]
    fn selecting_a_provider_asks_for_its_models_and_saves_nothing() {
        let mut harness = on_the_agent_page();

        view(&mut harness, OPENAI);

        assert!(matches!(harness.sent().as_slice(),
            [Command::ListModels { provider, .. }] if *provider == OPENAI.into()));
        assert_eq!(state(&harness).agent_viewed, OPENAI.into());
        assert_eq!(harness.app.gui_settings().agent_provider, CLAUDE.into());
        assert_eq!(config_text(&harness), "");
        assert_eq!(harness.app.agent_models(&OPENAI.into()), Some(&ModelList::Loading));
    }

    #[test]
    fn choosing_a_model_saves_provider_and_model_together() {
        let mut harness = on_the_agent_page();
        view(&mut harness, OPENAI);
        arrived(&mut harness, OPENAI, Ok(models(&["gpt-a", "gpt-b"])));
        harness.sent();

        harness.press(Message::SettingsAgentModelChosen("gpt-b".to_string()));

        assert!(matches!(harness.sent().as_slice(),
            [Command::SetAgentSettings { provider, model }] if *provider == OPENAI.into() && model == "gpt-b"));
        let written = config_text(&harness);
        assert!(written.contains("provider = \"openai\""), "{written}");
        assert!(written.contains("model = \"gpt-b\""), "{written}");
        assert_eq!(harness.app.gui_settings().agent_provider, OPENAI.into());
        assert_eq!(harness.app.gui_settings().agent_model, "gpt-b");
    }

    #[test]
    fn using_a_provider_with_an_empty_name_takes_its_default_model() {
        let mut harness = on_the_agent_page();
        harness.press(Message::SettingsAgentModelTyped("claude-x".to_string()));
        harness.press(Message::SettingsAgentModelApplied);
        view(&mut harness, CHATGPT);
        assert_eq!(state(&harness).agent_model_text, "");
        harness.sent();

        harness.press(Message::SettingsAgentModelApplied);

        assert!(matches!(harness.sent().as_slice(),
            [Command::SetAgentSettings { provider, model }] if *provider == CHATGPT.into() && model.is_empty()));
        assert!(!config_text(&harness).contains("claude-x"));
    }

    #[test]
    fn a_typed_name_is_kept_when_the_list_fails() {
        let mut harness = on_the_agent_page();
        harness.press(Message::SettingsAgentModelTyped("my-model".to_string()));

        arrived(&mut harness, CLAUDE, Err(porthmos_core::Message::new("no luck".to_string())));

        assert_eq!(state(&harness).agent_model_text, "my-model");
        assert_eq!(harness.app.agent_models(&CLAUDE.into()), Some(&ModelList::Failed("no luck".to_string())));
        assert_eq!(config_text(&harness), "");
    }

    #[test]
    fn a_late_list_for_another_provider_does_not_replace_the_viewed_one() {
        let mut harness = on_the_agent_page();
        view(&mut harness, OPENAI);

        arrived(&mut harness, CLAUDE, Ok(models(&["claude-x"])));

        assert_eq!(harness.app.agent_models(&OPENAI.into()), Some(&ModelList::Loading));
        assert_eq!(harness.app.agent_models(&CLAUDE.into()), Some(&ModelList::Ready(models(&["claude-x"]))));
    }

    #[test]
    fn refresh_asks_again_for_the_viewed_provider() {
        let mut harness = on_the_agent_page();
        view(&mut harness, OPENAI);
        arrived(&mut harness, OPENAI, Ok(models(&["gpt-a"])));
        harness.sent();

        harness.press(Message::SettingsAgentModelsRefreshed);

        assert!(matches!(harness.sent().as_slice(),
            [Command::ListModels { provider, .. }] if *provider == OPENAI.into()));
    }

    #[test]
    fn applying_a_model_writes_the_file_and_tells_core() {
        let mut harness = on_the_agent_page();

        harness.press(Message::SettingsAgentModelTyped("  claude-x  ".to_string()));
        assert!(harness.sent().is_empty());
        harness.press(Message::SettingsAgentModelApplied);

        assert!(matches!(harness.sent().as_slice(),
            [Command::SetAgentSettings { provider, model }] if *provider == CLAUDE.into() && model == "claude-x"));
        assert!(config_text(&harness).contains("model = \"claude-x\""));
        assert_eq!(harness.app.gui_settings().agent_model, "claude-x");
    }

    #[test]
    fn saving_a_key_sends_it_once_and_empties_the_field() {
        let mut harness = on_the_agent_page();
        type_key(&mut harness, CLAUDE, SENTINEL);

        harness.press(Message::SettingsAgentKeySaved(CLAUDE.into()));
        harness.press(Message::SettingsAgentKeySaved(CLAUDE.into()));

        assert!(matches!(harness.sent().as_slice(),
            [Command::SetProviderKey { provider, key }] if *provider == CLAUDE.into() && key.expose() == SENTINEL));
        assert_eq!(typed_key(&harness, CLAUDE), "");
    }

    #[test]
    fn a_blank_key_is_never_sent_by_save() {
        let mut harness = on_the_agent_page();
        type_key(&mut harness, CLAUDE, "   ");

        harness.press(Message::SettingsAgentKeySaved(CLAUDE.into()));

        assert!(harness.sent().is_empty());
    }

    #[test]
    fn removing_a_key_sends_an_empty_key_and_lists_again() {
        let mut harness = on_the_agent_page();
        view(&mut harness, OPENAI);
        harness.sent();
        type_key(&mut harness, OPENAI, SENTINEL);

        harness.press(Message::SettingsAgentKeyRemoved(OPENAI.into()));

        assert!(matches!(harness.sent().as_slice(),
            [Command::SetProviderKey { provider, key }] if *provider == OPENAI.into() && key.is_empty()));
        assert_eq!(typed_key(&harness, OPENAI), "");
        harness.feed(Event::ProviderKeySaved { provider: OPENAI.into(), session_only: false });
        assert!(matches!(harness.sent().as_slice(),
            [Command::ListProviders, Command::ListModels { provider, .. }] if *provider == OPENAI.into()));
    }

    #[test]
    fn a_key_saved_after_leaving_the_page_lists_nothing() {
        let mut harness = on_the_agent_page();
        harness.press(Message::SettingsCategoryChosen(SettingsCategory::General));

        harness.feed(Event::ProviderKeySaved { provider: CLAUDE.into(), session_only: false });

        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_unsaved_key_is_dropped_on_category_change_and_on_leaving() {
        let mut harness = on_the_agent_page();
        type_key(&mut harness, CLAUDE, SENTINEL);

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::General));
        assert_eq!(typed_key(&harness, CLAUDE), "");

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Agent));
        type_key(&mut harness, CLAUDE, SENTINEL);
        harness.press(Message::RailChosen(crate::view::rail::Rail::Files));
        open(&mut harness);
        assert_eq!(typed_key(&harness, CLAUDE), "");
        harness.press(Message::SettingsAgentKeySaved(CLAUDE.into()));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn debug_of_messages_and_settings_state_never_shows_the_key() {
        let mut harness = on_the_agent_page();
        let message = Message::SettingsAgentKeyTyped(CLAUDE.into(), Typed::new(SENTINEL.to_string()));
        assert!(!format!("{message:?}").contains(SENTINEL));
        harness.press(message);
        assert!(!format!("{:?}", state(&harness)).contains(SENTINEL));

        harness.press(Message::SettingsAgentKeySaved(CLAUDE.into()));

        let sent = harness.sent();
        assert!(!format!("{sent:?}").contains(SENTINEL));
        assert!(!config_text(&harness).contains(SENTINEL));
        assert!(!format!("{:?}", state(&harness)).contains(SENTINEL));
        assert!(harness.app.notices().iter().all(|notice| !notice.message.to_string().contains(SENTINEL)));
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn a_failed_config_write_shows_the_error_and_does_not_tell_core() {
        let mut harness = on_the_agent_page();
        std::fs::create_dir(config_path(&harness)).unwrap();

        view(&mut harness, OPENAI);
        harness.sent();
        harness.press(Message::SettingsAgentModelChosen("gpt-a".to_string()));
        assert!(!error_of(&harness).is_empty());
        harness.press(Message::SettingsAgentModelTyped("m".to_string()));
        harness.press(Message::SettingsAgentModelApplied);

        assert!(harness.sent().is_empty());
        assert_eq!(harness.app.gui_settings().agent_provider, CLAUDE.into());
        assert_eq!(harness.app.gui_settings().agent_model, "");
    }

    #[test]
    fn session_only_and_saved_and_missing_are_shown_per_provider() {
        let mut harness = on_the_agent_page();
        let shown = |harness: &Harness| [CLAUDE, OPENAI].map(|provider| harness.app.agent_key_state(&provider.into()));
        assert_eq!(shown(&harness), [KeyState::Checking, KeyState::Checking]);

        harness.feed(Event::Providers(vec![status(CLAUDE, true), status(OPENAI, false)]));
        assert_eq!(shown(&harness), [KeyState::Saved, KeyState::Missing]);

        harness.feed(Event::ProviderKeySaved { provider: OPENAI.into(), session_only: true });
        harness.feed(Event::Providers(vec![status(CLAUDE, true), status(OPENAI, true)]));
        assert_eq!(shown(&harness), [KeyState::Saved, KeyState::SessionOnly]);

        harness.press(Message::RailChosen(crate::view::rail::Rail::Files));
        open(&mut harness);
        harness.press(Message::SettingsCategoryChosen(SettingsCategory::Agent));
        harness.feed(Event::Providers(vec![status(CLAUDE, true), status(OPENAI, true)]));
        assert_eq!(shown(&harness), [KeyState::Saved, KeyState::SessionOnly]);
    }

    #[test]
    fn the_agent_note_opens_this_category() {
        let mut harness = Harness::new();
        harness.sent();

        harness.press(Message::AgentOpenSettings);
        assert_eq!(state(&harness).category, SettingsCategory::Agent);
        assert!(matches!(harness.sent().as_slice(), [Command::ListProviders, Command::ListModels { .. }, ..]));

        harness.press(Message::SettingsCategoryChosen(SettingsCategory::General));
        harness.press(Message::AgentOpenSettings);
        assert_eq!(state(&harness).category, SettingsCategory::Agent);
    }

    const COPILOT: ProviderKind = ProviderKind::Copilot;
    const RUNTIME_BYTES: u64 = 140_187_189;

    #[test]
    fn copilot_asks_before_downloading() {
        let mut harness = on_the_agent_page();
        harness.feed(Event::Providers(vec![status(COPILOT, false)]));
        assert_eq!(harness.app.copilot_state(), CopilotState::SignedOut);

        harness.press(Message::CopilotSignInPressed);
        assert!(matches!(harness.sent().as_slice(), [Command::CopilotSignIn { download_confirmed: false }]));

        harness.feed(Event::CopilotNeedsDownload { bytes: RUNTIME_BYTES });
        assert_eq!(harness.app.copilot_state(), CopilotState::Confirming { bytes: RUNTIME_BYTES });
        assert!(copilot_state_text(&harness.app.copilot_state()).contains("140"));

        harness.press(Message::CopilotDownloadConfirmed);
        assert!(matches!(harness.sent().as_slice(), [Command::CopilotSignIn { download_confirmed: true }]));
        harness.feed(Event::CopilotDownload { done: RUNTIME_BYTES / 2, total: RUNTIME_BYTES });
        assert!(copilot_state_text(&harness.app.copilot_state()).contains("49"));
    }

    #[test]
    fn refusing_the_copilot_download_goes_back_to_signed_out() {
        let mut harness = on_the_agent_page();
        harness.feed(Event::Providers(vec![status(COPILOT, false)]));
        harness.press(Message::CopilotSignInPressed);
        harness.feed(Event::CopilotNeedsDownload { bytes: RUNTIME_BYTES });
        harness.sent();

        harness.press(Message::CopilotCancelPressed);

        assert!(matches!(harness.sent().as_slice(), [Command::CopilotCancel]));
        assert_eq!(harness.app.copilot_state(), CopilotState::SignedOut);
    }

    #[test]
    fn the_copilot_code_is_shown_and_its_page_opened() {
        let mut harness = on_the_agent_page();
        harness.press(Message::CopilotSignInPressed);
        let address = "https://github.com/login/device";
        harness.feed(Event::CopilotSignInStarted {
            code: SignInUrl::new("ABCD-1234".to_string()),
            url: SignInUrl::new(address.to_string()),
        });

        assert!(copilot_state_text(&harness.app.copilot_state()).contains("ABCD-1234"));
        assert!(harness.launched()[0].spec.args.iter().any(|argument| argument == address));

        harness.feed(Event::CopilotSignInEnded { error: Some(porthmos_core::Message::new("refused")) });
        assert_eq!(harness.app.copilot_state(), CopilotState::Failed("refused".to_string()));
    }

    #[test]
    fn signing_out_of_copilot_passes_on_whether_to_remove_the_program() {
        let mut harness = on_the_agent_page();
        harness.feed(Event::Providers(vec![status(COPILOT, true)]));
        assert_eq!(harness.app.copilot_state(), CopilotState::SignedIn);
        harness.sent();

        harness.press(Message::CopilotRemoveToggled(true));
        harness.press(Message::CopilotSignOutPressed);

        assert!(matches!(harness.sent().as_slice(), [Command::CopilotSignOut { remove_runtime: true }]));
    }

    const CHATGPT: ProviderKind = ProviderKind::ChatGpt;

    #[test]
    fn signing_in_and_out_asks_core_and_follows_its_events() {
        let mut harness = on_the_agent_page();
        harness.feed(Event::Providers(vec![status(CHATGPT, false)]));
        assert_eq!(harness.app.chatgpt_state(), ChatGptState::SignedOut);

        harness.press(Message::ChatGptSignInPressed);
        assert!(matches!(harness.sent().as_slice(), [Command::ChatGptSignIn]));
        assert_eq!(harness.app.chatgpt_state(), ChatGptState::Waiting);

        let address = "https://auth.openai.com/authorize?state=s";
        harness.feed(Event::ChatGptSignInStarted { url: SignInUrl::new(address.to_string()) });
        let opened = harness.launched();
        assert_eq!(opened.len(), 1);
        assert!(opened[0].spec.args.iter().any(|argument| argument == address));

        harness.feed(Event::ChatGptSignInEnded { error: None });
        harness.feed(Event::ProviderKeySaved { provider: CHATGPT.into(), session_only: false });
        assert!(harness.sent().iter().any(|command| matches!(command, Command::ListProviders)));
        harness.feed(Event::Providers(vec![status(CHATGPT, true)]));
        assert_eq!(harness.app.chatgpt_state(), ChatGptState::SignedIn);

        harness.press(Message::ChatGptSignOutPressed);
        assert!(matches!(harness.sent().as_slice(), [Command::ChatGptSignOut]));
    }

    #[test]
    fn a_failed_sign_in_shows_the_reason_until_the_next_try() {
        let mut harness = on_the_agent_page();
        harness.feed(Event::Providers(vec![status(CHATGPT, false)]));
        harness.press(Message::ChatGptSignInPressed);

        harness.feed(Event::ChatGptSignInEnded { error: Some(porthmos_core::Message::new("refused")) });
        assert_eq!(harness.app.chatgpt_state(), ChatGptState::Failed("refused".to_string()));

        harness.press(Message::ChatGptSignInPressed);
        assert_eq!(harness.app.chatgpt_state(), ChatGptState::Waiting);
    }

    #[test]
    fn the_usage_page_opens_in_the_browser_and_the_sign_in_address_never_shows_in_debug() {
        let mut harness = on_the_agent_page();

        harness.press(Message::ChatGptUsagePressed);

        let opened = harness.launched();
        assert!(opened[0].spec.args.iter().any(|argument| argument == porthmos_core::CHATGPT_USAGE_URL));
        let event = Event::ChatGptSignInStarted { url: SignInUrl::new("https://x/?state=secret-state".to_string()) };
        assert!(!format!("{:?}", Message::Core(event)).contains("secret-state"));
    }

    #[test]
    fn a_sign_in_kept_only_for_this_session_says_so() {
        let mut harness = on_the_agent_page();

        harness.feed(Event::ProviderKeySaved { provider: CHATGPT.into(), session_only: true });
        harness.feed(Event::Providers(vec![status(CHATGPT, true)]));

        assert_eq!(harness.app.chatgpt_state(), ChatGptState::SignedInSessionOnly);
    }

    fn id(text: &str) -> porthmos_core::ProviderId {
        porthmos_core::ProviderId::parse(text).unwrap()
    }

    fn endpoint_commands(harness: &mut Harness) -> Vec<(String, String, bool, u64)> {
        harness
            .sent()
            .into_iter()
            .filter_map(|command| match command {
                Command::SetEndpoint { provider, address, runs_here, context_window } => {
                    Some((provider.to_string(), address, runs_here, context_window))
                }
                _ => None,
            })
            .collect()
    }

    fn on_server(text: &str) -> Harness {
        let mut harness = on_the_agent_page();
        harness.press(Message::SettingsAgentProviderChosen(id(text)));
        harness.sent();
        harness
    }

    fn apply_endpoint(harness: &mut Harness, address: &str, context: &str) {
        harness.press(Message::SettingsEndpointAddressTyped(address.to_string()));
        harness.press(Message::SettingsEndpointContextTyped(context.to_string()));
        harness.press(Message::SettingsEndpointApplied);
    }

    fn runs_here(harness: &Harness, text: &str) -> bool {
        harness.app.gui_settings().providers.get(&id(text)).is_some_and(|settings| settings.runs_here)
    }

    #[test]
    fn local_providers_show_address_tick_and_context() {
        let ids = harness_ids(&on_the_agent_page());
        assert_eq!(ids, ["anthropic", "openai", "chatgpt", "copilot", "ollama", "lmstudio", "llamacpp"]);

        let harness = on_server("ollama");

        assert_eq!(state(&harness).agent_address_text, "http://localhost:11434");
        assert_eq!(state(&harness).agent_context_text, "16384");
        assert!(harness.app.agent_tick_available());
    }

    fn harness_ids(harness: &Harness) -> Vec<String> {
        harness.app.agent_provider_ids().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_tick_is_off_for_a_new_provider() {
        let mut harness = on_server("ollama");
        assert!(!runs_here(&harness, "ollama"));

        harness.press(Message::SettingsEndpointRunsHere(true));

        assert_eq!(endpoint_commands(&mut harness), [("ollama".into(), "http://localhost:11434".into(), true, 16_384)]);
        assert!(runs_here(&harness, "ollama"));
        assert!(config_text(&harness).contains("runs_here = true"));

        apply_endpoint(&mut harness, "http://localhost:9999", "32768");
        assert_eq!(endpoint_commands(&mut harness), [("ollama".into(), "http://localhost:9999".into(), false, 32_768)]);
        assert!(!runs_here(&harness, "ollama"));

        harness.press(Message::SettingsEndpointRunsHere(true));
        apply_endpoint(&mut harness, "http://localhost:9999", "16384");
        assert!(runs_here(&harness, "ollama"), "the tick stays while the address does");
    }

    #[test]
    fn the_tick_is_unavailable_for_another_machine() {
        let mut harness = on_server("ollama");
        apply_endpoint(&mut harness, "https://gpu.example", "16384");
        harness.sent();

        assert!(!harness.app.agent_tick_available());
        harness.press(Message::SettingsEndpointRunsHere(true));

        assert!(harness.sent().is_empty());
        assert!(!runs_here(&harness, "ollama"));
    }

    #[test]
    fn a_bad_address_is_explained_and_not_saved() {
        let mut harness = on_server("lmstudio");
        for (address, context) in [
            ("http://gpu-box:1234", "16384"),
            ("https://user:hunter2@x.example", "16384"),
            ("nonsense", "16384"),
            ("http://localhost:1234", "100"),
            ("http://localhost:1234", "lots"),
        ] {
            apply_endpoint(&mut harness, address, context);

            assert!(!error_of(&harness).is_empty(), "{address} {context}");
            assert!(!error_of(&harness).contains("hunter2"));
            assert!(endpoint_commands(&mut harness).is_empty(), "{address} {context}");
        }
        assert!(!config_text(&harness).contains("providers"));
    }

    #[test]
    fn a_key_is_not_saved_while_the_address_is_only_typed() {
        let mut harness = on_server("ollama");
        harness.press(Message::SettingsEndpointAddressTyped("https://gpu.example".to_string()));
        harness.press(Message::SettingsAgentKeyTyped(id("ollama"), Typed::new(SENTINEL.to_string())));

        harness.press(Message::SettingsAgentKeySaved(id("ollama")));

        assert!(harness.sent().is_empty());
        assert!(!error_of(&harness).is_empty());
    }

    #[test]
    fn adding_and_removing_a_server() {
        let mut harness = on_the_agent_page();
        let add = |harness: &mut Harness, name: &str, address: &str| {
            harness.press(Message::SettingsServerNameTyped(name.to_string()));
            harness.press(Message::SettingsServerAddressTyped(address.to_string()));
            harness.press(Message::SettingsServerAdded);
        };
        for (name, address) in [("", "https://llm.example/v1"), ("two words", "https://llm.example/v1"), ("ok", "")] {
            add(&mut harness, name, address);
            assert!(!error_of(&harness).is_empty(), "{name:?} {address:?}");
            assert!(endpoint_commands(&mut harness).is_empty());
        }

        add(&mut harness, " gateway ", "https://llm.example/v1");

        assert_eq!(
            endpoint_commands(&mut harness),
            [("compatible:gateway".into(), "https://llm.example/v1".into(), false, 16_384)]
        );
        assert_eq!(state(&harness).agent_viewed, id("compatible:gateway"));
        assert_eq!(state(&harness).agent_server_name, "");
        assert!(harness_ids(&harness).contains(&"compatible:gateway".to_string()));
        assert!(config_text(&harness).contains("[providers.compatible.gateway]"));

        add(&mut harness, "gateway", "https://other.example/v1");
        assert!(!error_of(&harness).is_empty());
        assert!(endpoint_commands(&mut harness).is_empty());

        harness.press(Message::SettingsServerRemoved);

        assert!(harness.sent().iter().any(|command| matches!(command,
            Command::RemoveProvider { provider } if *provider == id("compatible:gateway"))));
        assert!(!harness_ids(&harness).contains(&"compatible:gateway".to_string()));
        assert!(!config_text(&harness).contains("gateway]"));
        assert_eq!(state(&harness).agent_viewed, CLAUDE.into());
        harness.feed(Event::ProviderKeySaved { provider: id("compatible:gateway"), session_only: false });
        assert!(harness.sent().iter().all(|command| !matches!(command, Command::ListModels { .. })));
    }

    #[test]
    fn a_server_key_shows_as_saved_when_core_says_so() {
        let mut harness = on_server("ollama");
        assert_eq!(harness.app.agent_key_state(&id("ollama")), KeyState::Checking);
        let status = |has_key| ProviderStatus {
            provider: id("ollama"),
            configured: true,
            has_key,
            model: String::new(),
            locality: Locality::Cloud,
        };

        harness.feed(Event::Providers(vec![status(false)]));
        assert_eq!(harness.app.agent_key_state(&id("ollama")), KeyState::Missing);
        harness.feed(Event::Providers(vec![status(true)]));
        assert_eq!(harness.app.agent_key_state(&id("ollama")), KeyState::Saved);
    }

    #[test]
    fn removing_the_server_in_use_goes_back_to_claude() {
        let mut harness = on_the_agent_page();
        harness.press(Message::SettingsServerNameTyped("gateway".to_string()));
        harness.press(Message::SettingsServerAddressTyped("https://llm.example/v1".to_string()));
        harness.press(Message::SettingsServerAdded);
        harness.press(Message::SettingsAgentModelTyped("m".to_string()));
        harness.press(Message::SettingsAgentModelApplied);
        assert_eq!(harness.app.gui_settings().agent_provider, id("compatible:gateway"));
        harness.sent();

        harness.press(Message::SettingsServerRemoved);

        assert_eq!(harness.app.gui_settings().agent_provider, CLAUDE.into());
        assert_eq!(harness.app.gui_settings().agent_model, "");
        assert!(harness.sent().iter().any(|command| matches!(command,
            Command::SetAgentSettings { provider, model } if *provider == CLAUDE.into() && model.is_empty())));
        assert!(!config_text(&harness).contains("gateway"));
    }
}

fn choose(harness: &mut Harness, rail: Rail) {
    harness.press(Message::RailChosen(rail));
}

#[test]
fn settings_open_in_the_main_window() {
    let mut harness = Harness::new();

    open(&mut harness);

    assert_eq!(harness.app.workspace(), Workspace::Settings);
    assert!(harness.app.settings_open());
    let main = harness.main_id();
    drop(harness.app.view_of(main));
}

#[test]
fn choosing_settings_again_keeps_what_was_typed() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsEditorTyped("half typed".to_string()));

    choose(&mut harness, Rail::Settings);

    assert_eq!(state(&harness).editor_text, "half typed");
}

#[test]
fn leaving_settings_drops_a_shortcut_being_recorded() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    choose(&mut harness, Rail::Files);
    assert!(!harness.app.settings_open());
    choose(&mut harness, Rail::Settings);
    ctrl(&mut harness, "o");

    assert_eq!(state(&harness).capturing, None);
    assert_eq!(lookup(&harness, character("o"), Modifiers::CTRL), None);
    assert!(!config_path(&harness).exists());
}

#[test]
fn leaving_settings_for_another_view_by_any_route_drops_the_state() {
    for leave in [Rail::Connections, Rail::Activity] {
        let mut harness = Harness::new();
        open(&mut harness);

        choose(&mut harness, leave);

        assert!(!harness.app.settings_open(), "{leave:?}");
        assert_ne!(harness.app.workspace(), Workspace::Settings, "{leave:?}");
    }
}

#[test]
fn escape_in_settings_returns_to_files() {
    let mut harness = Harness::new();
    open(&mut harness);

    named(&mut harness, Named::Escape);

    assert_eq!(harness.app.workspace(), Workspace::Files);
    assert!(!harness.app.settings_open());
}

#[test]
fn the_settings_shortcut_closes_the_settings_again() {
    let mut harness = Harness::new();
    open(&mut harness);

    ctrl(&mut harness, ",");

    assert_eq!(harness.app.workspace(), Workspace::Files);
}

#[test]
fn agent_settings_opens_on_the_agent_category() {
    let mut harness = Harness::new();

    harness.press(Message::AgentOpenSettings);

    assert_eq!(harness.app.workspace(), Workspace::Settings);
    assert_eq!(state(&harness).category, crate::settings_view::SettingsCategory::Agent);
}

#[test]
fn typing_in_a_settings_field_never_runs_a_file_action() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsEditorTyped("vim".to_string()));
    let cursor = harness.app.local().panel.cursor();

    for key in ["j", "q", "e", "p"] {
        press(&mut harness, character(key), Modifiers::empty());
    }
    named(&mut harness, Named::Delete);
    named(&mut harness, Named::F5);

    assert!(harness.app.modal().is_none());
    assert!(!harness.app.is_closing());
    assert_eq!(harness.app.local().panel.cursor(), cursor);
    assert!(harness.sent().is_empty());
    assert_eq!(state(&harness).editor_text, "vim");
}

#[test]
fn a_global_shortcut_still_works_on_the_settings_page() {
    let mut harness = Harness::new();
    open(&mut harness);

    ctrl(&mut harness, "p");

    assert!(matches!(harness.app.tool(), Some(crate::tools::Tool::Palette(_))));
}

#[test]
fn recording_takes_the_terminal_focus_chord_instead_of_leaving() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsChangePressed(Action::Refresh));

    press(&mut harness, Key::Named(Named::Space), Modifiers::CTRL | Modifiers::SHIFT);

    assert_eq!(harness.app.workspace(), Workspace::Settings);
    assert!(state(&harness).capturing.is_none() || state(&harness).message.is_some());
}

#[test]
fn a_new_transfer_does_not_leave_the_settings() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.app.open_for_new_transfers();

    assert_eq!(harness.app.workspace(), Workspace::Settings);
    assert!(harness.app.settings_open());
}

#[test]
fn leaving_settings_takes_the_keyboard_focus_with_it() {
    let mut harness = Harness::new();
    open(&mut harness);

    let units = harness.app.update(Message::RailChosen(Rail::Files)).units();

    assert_eq!(units, 1);
}

#[test]
fn command_rules_are_added_saved_sent_and_removed() {
    use crate::settings_view::RuleList;

    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsRuleTyped(RuleList::Deny, "  reboot ".into()));
    harness.press(Message::SettingsRuleAdded(RuleList::Deny));
    harness.press(Message::SettingsRuleAdded(RuleList::Deny));

    let saved = config_text(&harness);
    assert!(saved.contains("deny_commands = [\"reboot\"]"), "{saved}");
    let sent = harness.sent();
    assert!(matches!(sent.as_slice(), [Command::SetCommandRules { rules }] if rules.deny == ["reboot"]), "{sent:?}");

    harness.press(Message::SettingsRuleRemoved(RuleList::Deny, 0));
    assert!(!config_text(&harness).contains("deny_commands"));
    assert!(matches!(harness.sent().as_slice(), [Command::SetCommandRules { rules }] if rules.deny.is_empty()));
}

#[test]
fn never_send_paths_are_kept_per_connection_and_for_all() {
    use crate::settings_view::RuleList;

    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsRuleTyped(RuleList::NeverSend, "*.vault".into()));
    harness.press(Message::SettingsRuleAdded(RuleList::NeverSend));
    harness.press(Message::SettingsNeverSendHost(Some("prod web".into())));
    harness.press(Message::SettingsRuleTyped(RuleList::NeverSend, "/srv/customers/**".into()));
    harness.press(Message::SettingsRuleAdded(RuleList::NeverSend));

    let saved = config_text(&harness);
    assert!(saved.contains("never_send_paths = [\"*.vault\"]"), "{saved}");
    assert!(saved.contains("[redaction.hosts.\"prod web\"]"), "{saved}");
    let sent = harness.sent();
    assert!(
        matches!(sent.last(), Some(Command::SetRedaction { redaction }) if redaction.hosts["prod web"] == ["/srv/customers/**"]),
        "{sent:?}"
    );

    harness.press(Message::SettingsRuleRemoved(RuleList::NeverSend, 0));
    let saved = config_text(&harness);
    assert!(!saved.contains("prod web") && saved.contains("*.vault"), "{saved}");
}

#[test]
fn a_policy_is_only_removed_once_confirmed() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsPolicyNameTyped("careful".into()));
    harness.press(Message::SettingsPolicyAdded);

    harness.press(Message::SettingsPolicyRemoved);
    harness.press(Message::ModalDeclined);
    assert!(config_text(&harness).contains("careful"));

    harness.press(Message::SettingsPolicyRemoved);
    harness.press(Message::ModalAccepted);
    assert!(!config_text(&harness).contains("careful"));
}

#[test]
fn the_agent_pages_are_chosen_from_the_side_menu() {
    use crate::settings_view::{AgentPage, SettingsCategory};

    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::SettingsCategoryChosen(SettingsCategory::Agent));

    for page in AgentPage::ALL {
        harness.press(Message::SettingsAgentPageChosen(page));
        assert_eq!(harness.app.settings_state().unwrap().agent_page, page);
        let _ = crate::view::settings::page(&harness.app);
        let _ = crate::view::settings::side(&harness.app);
    }
}

#[test]
fn a_typed_field_is_saved_when_you_move_on() {
    use crate::settings_view::SettingsCategory;

    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsEditorTyped("vi".into()));
    assert!(!config_text(&harness).contains("editor = \"vi\""));
    harness.press(Message::SettingsCategoryChosen(SettingsCategory::Appearance));
    assert!(config_text(&harness).contains("editor = \"vi\""));

    harness.press(Message::SettingsTerminalTyped("kitty".into()));
    harness.press(Message::RailChosen(crate::view::rail::Rail::Files));
    assert!(config_text(&harness).contains("command = \"kitty\""));
}

#[test]
fn a_value_that_cannot_be_saved_is_still_reported_after_moving_on() {
    use crate::settings_view::{SettingsCategory, SettingsMessage};

    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::SettingsSearchDepthTyped("lots".into()));
    harness.press(Message::SettingsCategoryChosen(SettingsCategory::Appearance));

    let message = &harness.app.settings_state().unwrap().message;
    assert!(matches!(message, Some(SettingsMessage::Error(_))), "{message:?}");
}

mod look_and_density {
    use porthmos_core::theme::{ACCENT_CHOICES, ThemeBase};

    use super::*;
    use crate::settings_view::{RowDensity, interface_from_frontend};

    #[test]
    fn the_system_theme_is_followed_until_a_base_is_chosen() {
        let mut harness = Harness::new();

        harness.press(Message::SystemThemeChanged(iced::theme::Mode::Light));
        assert!(harness.app.palette().light);

        open(&mut harness);
        harness.press(Message::SettingsThemeChosen(ThemeBase::Dark));
        harness.press(Message::SystemThemeChanged(iced::theme::Mode::Dark));
        harness.press(Message::SystemThemeChanged(iced::theme::Mode::Light));

        assert!(!harness.app.palette().light);
    }

    #[test]
    fn a_chosen_accent_is_saved_applied_and_can_be_taken_back() {
        let mut harness = Harness::new();
        open(&mut harness);
        let before = harness.app.palette().accent;

        harness.press(Message::SettingsAccentChosen(Some(ACCENT_CHOICES[1])));
        assert!(config_text(&harness).contains("accent = \"#14a3a3\""));
        assert_ne!(harness.app.palette().accent, before);

        harness.press(Message::SettingsAccentChosen(None));
        assert!(!config_text(&harness).contains("accent"));
        assert_eq!(harness.app.palette().accent, before);
    }

    #[test]
    fn the_text_size_scales_the_window_and_the_room_inside_it() {
        let mut harness = Harness::new();
        harness.app.set_window_size(iced::Size::new(1300.0, 650.0));
        open(&mut harness);

        harness.press(Message::SettingsTextSizeTyped("15".to_string()));
        harness.press(Message::SettingsTextSizeApplied);

        assert!(config_text(&harness).contains("text_size = 15"));
        assert!((harness.app.scale_factor() - 15.0 / 13.0).abs() < 0.001);
        assert!((harness.app.window_size.width - 1300.0 * 13.0 / 15.0).abs() < 0.01);
    }

    #[test]
    fn the_row_density_is_saved_and_changes_the_row_height() {
        let mut harness = Harness::new();
        open(&mut harness);

        harness.press(Message::SettingsRowDensityChosen(RowDensity::Roomy));

        assert!(config_text(&harness).contains("row_density = \"roomy\""));
        assert_eq!(harness.app.row_height(), RowDensity::Roomy.row_height());
    }

    #[test]
    fn a_text_size_outside_the_range_is_refused_and_not_saved() {
        let mut harness = Harness::new();
        harness.press(Message::SettingsTextSizeTyped("80".to_string()));
        harness.press(Message::SettingsTextSizeApplied);
        assert_eq!(harness.app.gui_settings().text_size, 13);
        assert!(crate::settings_view::text_size_from_text(" 18 ").is_some());
        assert!(crate::settings_view::text_size_from_text("8").is_none());
        assert!(crate::settings_view::text_size_from_text("abc").is_none());
    }

    #[test]
    fn a_saved_text_size_and_density_are_read_back_and_bad_values_are_reported() {
        let good: toml::Table = toml::from_str("[gui]\ntext_size = 14\nrow_density = \"compact\"\n").unwrap();
        assert_eq!(interface_from_frontend(&good), (14, RowDensity::Compact, Vec::new()));

        let bad: toml::Table = toml::from_str("[gui]\ntext_size = 40\nrow_density = 3\n").unwrap();
        let (size, density, warnings) = interface_from_frontend(&bad);
        assert_eq!((size, density, warnings.len()), (13, RowDensity::Regular, 2));
    }
}

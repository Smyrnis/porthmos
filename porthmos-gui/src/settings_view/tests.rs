use porthmos_core::UpdateMode;

use super::{
    GuiSettings, LogsField, SettingsState, editor_from_text, logs_initial_lines_from_text, logs_max_lines_from_text,
    logs_range_text, search_depth_from_text, search_results_from_text,
};

fn settings(editor: Option<&str>) -> GuiSettings {
    GuiSettings {
        command_rules: Default::default(),
        redaction: Default::default(),
        editor: editor.map(str::to_string),
        terminal: None,
        embedded_terminal: true,
        auto_upload: true,
        compare_limit_mib: 1,
        update_mode: UpdateMode::Notify,
        search_preview: false,
        search_max_depth: 16,
        search_max_results: 1000,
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
    }
}

#[test]
fn state_starts_from_the_settings() {
    let state = SettingsState::new(&settings(Some("code --wait")));

    assert_eq!(state.editor_text, "code --wait");
    assert_eq!(state.capturing, None);
    assert_eq!(state.message, None);
    assert_eq!(SettingsState::new(&settings(None)).editor_text, "");
}

#[test]
fn a_blank_editor_text_means_none() {
    assert_eq!(editor_from_text(""), None);
    assert_eq!(editor_from_text("   \t"), None);
    assert_eq!(editor_from_text("  code --wait "), Some("code --wait".to_string()));
}

#[test]
fn the_defaults_match_the_core_defaults() {
    let defaults = GuiSettings::default();

    assert_eq!(defaults.editor, None);
    assert!(defaults.auto_upload);
    assert_eq!(defaults.update_mode, UpdateMode::Auto);
    assert!(!defaults.search_preview);
}

#[test]
fn the_state_starts_with_the_saved_terminal_command() {
    let settings = GuiSettings { terminal: Some("kitty".to_string()), ..GuiSettings::default() };

    assert_eq!(SettingsState::new(&settings).terminal_text, "kitty");
    assert_eq!(SettingsState::new(&GuiSettings::default()).terminal_text, "");
    assert_eq!(GuiSettings::default().terminal, None);
}

mod categories {
    use super::super::{SettingsCategory, SettingsSection, SettingsState};
    use crate::settings_view::GuiSettings;

    #[test]
    fn the_categories_come_in_a_fixed_order_with_their_titles() {
        let titles: Vec<_> = SettingsCategory::ALL.iter().map(|category| category.title()).collect();

        assert_eq!(
            titles,
            vec!["General", "Appearance", "Files and editing", "Terminal", "Connections", "Shortcuts", "Agent"]
        );
    }

    #[test]
    fn the_settings_open_on_the_first_category() {
        assert_eq!(SettingsState::new(&GuiSettings::default()).category, SettingsCategory::General);
    }

    #[test]
    fn every_section_belongs_to_exactly_one_category() {
        let all = [
            SettingsSection::Language,
            SettingsSection::Shortcuts,
            SettingsSection::Appearance,
            SettingsSection::Editing,
            SettingsSection::Terminal,
            SettingsSection::Search,
            SettingsSection::Startup,
            SettingsSection::Connections,
            SettingsSection::Updates,
            SettingsSection::Refresh,
            SettingsSection::Logs,
            SettingsSection::Agent,
        ];

        for section in all {
            let homes = SettingsCategory::ALL.iter().filter(|category| category.sections().contains(&section)).count();
            assert_eq!(homes, 1, "{section:?}");
        }
        let total: usize = SettingsCategory::ALL.iter().map(|category| category.sections().len()).sum();
        assert_eq!(total, all.len());
    }

    #[test]
    fn no_category_is_empty() {
        for category in SettingsCategory::ALL {
            assert!(!category.sections().is_empty(), "{category:?}");
        }
    }

    #[test]
    fn general_holds_the_language_startup_update_refresh_and_logs_options() {
        assert_eq!(
            SettingsCategory::General.sections(),
            &[
                SettingsSection::Language,
                SettingsSection::Startup,
                SettingsSection::Updates,
                SettingsSection::Refresh,
                SettingsSection::Logs
            ]
        );
    }

    #[test]
    fn a_search_matches_any_of_the_texts_without_minding_case() {
        use super::super::setting_matches;

        assert!(setting_matches("", &["anything"]));
        assert!(setting_matches(" THEME ", &["Colour theme", "help"]));
        assert!(setting_matches("kept", &["Theme", "Colours are kept"]));
        assert!(!setting_matches("proxy", &["Theme", "help"]));
    }
}

#[test]
fn the_search_limit_fields_start_from_the_saved_values() {
    let state = SettingsState::new(&GuiSettings { search_max_depth: 7, search_max_results: 90, ..settings(None) });

    assert_eq!((state.search_depth_text.as_str(), state.search_results_text.as_str()), ("7", "90"));
}

#[test]
fn search_depth_text_accepts_one_to_sixty_four() {
    assert_eq!(search_depth_from_text(" 1 "), Some(1));
    assert_eq!(search_depth_from_text("64"), Some(64));
    for text in ["", "0", "65", "-1", "1.5", "deep"] {
        assert_eq!(search_depth_from_text(text), None, "{text:?}");
    }
}

#[test]
fn search_results_text_accepts_ten_to_ten_thousand() {
    assert_eq!(search_results_from_text(" 10 "), Some(10));
    assert_eq!(search_results_from_text("10000"), Some(10000));
    for text in ["", "9", "10001", "-10", "1e3", "many"] {
        assert_eq!(search_results_from_text(text), None, "{text:?}");
    }
}

#[test]
fn the_search_limit_defaults_match_the_core_defaults() {
    let defaults = GuiSettings::default();
    let core = porthmos_core::config::SearchSettings::default();

    assert_eq!((defaults.search_max_depth, defaults.search_max_results), (core.max_depth, core.max_results));
}

#[test]
fn the_refresh_fields_start_from_the_saved_intervals() {
    use porthmos_core::{RefreshSetting, RefreshSettings};
    let refresh = RefreshSettings {
        health: RefreshSetting { auto: true, interval_seconds: 15 },
        services: RefreshSetting { auto: false, interval_seconds: 60 },
        ports: RefreshSetting::default(),
    };

    let state = SettingsState::new(&GuiSettings { refresh, ..settings(None) });

    assert_eq!(state.refresh_text, ["15", "60", "10"]);
}

#[test]
fn a_refresh_interval_must_be_a_whole_number_from_two_to_three_hundred() {
    use super::refresh_seconds_from_text;

    assert_eq!(refresh_seconds_from_text("2"), Some(2));
    assert_eq!(refresh_seconds_from_text(" 300 "), Some(300));
    for text in ["", "   ", "1", "301", "x", "-3", "1.5"] {
        assert_eq!(refresh_seconds_from_text(text), None, "{text:?}");
    }
}

#[test]
fn the_logs_fields_accept_only_whole_numbers_inside_their_ranges() {
    assert_eq!(logs_max_lines_from_text(" 1000 "), Some(1000));
    assert_eq!(logs_max_lines_from_text("200000"), Some(200000));
    for text in ["", "0", "999", "200001", "abc", "-5", "1.5", "5000000000"] {
        assert_eq!(logs_max_lines_from_text(text), None, "{text:?}");
    }

    assert_eq!(logs_initial_lines_from_text("0"), Some(0));
    assert_eq!(logs_initial_lines_from_text("5000"), Some(5000));
    for text in ["", "5001", "x", "-1"] {
        assert_eq!(logs_initial_lines_from_text(text), None, "{text:?}");
    }
}

#[test]
fn the_settings_state_starts_with_the_saved_logs_numbers() {
    let mut saved = GuiSettings::default();
    saved.logs.max_lines = 4321;
    saved.logs.initial_lines = 12;

    let state = SettingsState::new(&saved);

    assert_eq!(state.logs_max_text, "4321");
    assert_eq!(state.logs_initial_text, "12");
}

#[test]
fn the_logs_range_text_names_both_ends() {
    assert_eq!(logs_range_text(LogsField::MaxLines), "Enter a whole number from 1000 to 200000.");
    assert_eq!(logs_range_text(LogsField::InitialLines), "Enter a whole number from 0 to 5000.");
}

#[test]
fn a_fixed_start_folder_must_be_an_existing_absolute_folder_and_blank_clears_it() {
    use super::{StartFolder, start_folder_from_text};

    let temp = std::env::temp_dir().to_string_lossy().into_owned();
    assert_eq!(start_folder_from_text(&format!("  {temp} ")), Some(StartFolder::Fixed(temp)));
    assert_eq!(start_folder_from_text("  "), Some(StartFolder::Last));
    assert_eq!(start_folder_from_text("relative/folder"), None);
    assert_eq!(start_folder_from_text("/no/such/folder/for/porthmos"), None);
}

#[test]
fn the_start_folder_is_read_from_the_gui_table() {
    use super::{StartFolder, start_folder_from_frontend};

    let table = |text: &str| text.parse::<toml::Table>().unwrap();
    assert_eq!(start_folder_from_frontend(&table("")).0, StartFolder::Last);
    assert_eq!(start_folder_from_frontend(&table("[gui]\nstart_folder = \"home\"")).0, StartFolder::Home);
    let work = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    let fixed = start_folder_from_frontend(&table(&format!("[gui]\nstart_folder = \"{work}\"")));
    assert_eq!(fixed, (StartFolder::Fixed(work), None));
    let bad = start_folder_from_frontend(&table("[gui]\nstart_folder = \"relative\""));
    assert_eq!(bad.0, StartFolder::Last);
    assert!(bad.1.is_some());
}

fn face(families: &[&str], monospaced: bool) -> (Vec<String>, bool) {
    (families.iter().map(|family| family.to_string()).collect(), monospaced)
}

#[test]
fn a_font_must_be_installed_and_monospaced_and_the_bundled_one_always_works() {
    use super::{FontProblem, font_problem};

    let faces = [
        face(&["DejaVu Sans Mono"], true),
        face(&["DejaVu Sans"], false),
        face(&["Mixed"], false),
        face(&["Mixed"], true),
    ];

    assert_eq!(font_problem("dejavu sans mono", &faces), None);
    assert_eq!(font_problem("DejaVu Sans", &faces), Some(FontProblem::NotMonospaced));
    assert_eq!(font_problem("Comic Neue", &faces), Some(FontProblem::NotInstalled));
    assert_eq!(font_problem("Mixed", &faces), None);
    assert_eq!(font_problem("ibm plex mono", &[]), None);
}

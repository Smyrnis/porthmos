use porthmos_agent::AgentConfig;
use porthmos_provider::ProviderKind;

use super::*;
use crate::listing::{SortKey, SortOrder};

#[test]
fn settings_from_file_uses_defaults_when_panel_is_absent() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert!(!settings.panel.show_hidden);
    assert_eq!(settings.panel.sort.key, SortKey::Name);
    assert_eq!(settings.panel.sort.order, SortOrder::Ascending);
}

#[test]
fn settings_from_file_accepts_valid_panel_values() {
    let file = SettingsFile {
        panel: PanelSettingsFile {
            show_hidden: Some(true),
            sort_key: Some("size".to_string()),
            sort_order: Some("descending".to_string()),
        },
        frontend: toml::Table::new(),
        transfers: TransferSettingsFile::default(),
        edit: EditSettingsFile::default(),
        terminal: TerminalSettingsFile::default(),
        update: UpdateSettingsFile::default(),
        search: SearchSettingsFile::default(),
        startup: StartupSettingsFile::default(),
        connection: ConnectionSettingsFile::default(),
        lock: LockSettingsFile::default(),
        refresh: RefreshSettingsFile::default(),
        logs: LogsSettingsFile::default(),
        redaction: RedactionSettingsFile::default(),
        agent: AgentSettingsFile::default(),
        providers: None,
        general: GeneralSettingsFile::default(),
    };

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert!(settings.panel.show_hidden);
    assert_eq!(settings.panel.sort.key, SortKey::Size);
    assert_eq!(settings.panel.sort.order, SortOrder::Descending);
}

#[test]
fn settings_from_file_falls_back_and_warns_on_an_unknown_sort_key() {
    let file = SettingsFile {
        panel: PanelSettingsFile { show_hidden: None, sort_key: Some("date".to_string()), sort_order: None },
        frontend: toml::Table::new(),
        transfers: TransferSettingsFile::default(),
        edit: EditSettingsFile::default(),
        terminal: TerminalSettingsFile::default(),
        update: UpdateSettingsFile::default(),
        search: SearchSettingsFile::default(),
        startup: StartupSettingsFile::default(),
        connection: ConnectionSettingsFile::default(),
        lock: LockSettingsFile::default(),
        refresh: RefreshSettingsFile::default(),
        logs: LogsSettingsFile::default(),
        redaction: RedactionSettingsFile::default(),
        agent: AgentSettingsFile::default(),
        providers: None,
        general: GeneralSettingsFile::default(),
    };

    let (settings, warnings) = settings_from_file(file);

    assert_eq!(settings.panel.sort.key, SortKey::Name);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("date"));
}

#[test]
fn settings_from_file_passes_keys_through_unvalidated() {
    let file: SettingsFile = toml::from_str("[keys]\nquit = \"ctrl+q\"\n[panel]\nshow_hidden = true\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert!(settings.panel.show_hidden);
    assert_eq!(settings.frontend["keys"]["quit"].as_str(), Some("ctrl+q"));
}

#[test]
fn max_parallel_defaults_to_four() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert_eq!(settings.transfers.max_parallel, 4);
}

#[test]
fn max_parallel_uses_an_explicit_value() {
    let file = SettingsFile {
        transfers: TransferSettingsFile { max_parallel: Some(8), on_conflict: None },
        ..SettingsFile::default()
    };

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert_eq!(settings.transfers.max_parallel, 8);
}

#[test]
fn max_parallel_below_one_falls_back_to_one_with_a_warning() {
    for value in [0, -3] {
        let file = SettingsFile {
            transfers: TransferSettingsFile { max_parallel: Some(value), on_conflict: None },
            ..SettingsFile::default()
        };

        let (settings, warnings) = settings_from_file(file);

        assert_eq!(settings.transfers.max_parallel, 1);
        assert_eq!(warnings, vec!["transfers.max_parallel must be at least 1, using 1".to_string()]);
    }
}

#[test]
fn negative_max_parallel_still_parses_the_rest_of_the_config() {
    let file: SettingsFile = toml::from_str("[panel]\nshow_hidden = true\n\n[transfers]\nmax_parallel = -2\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(settings.panel.show_hidden);
    assert_eq!(settings.transfers.max_parallel, 1);
}

#[test]
fn max_parallel_above_the_cap_is_limited_with_a_warning() {
    let file = SettingsFile {
        transfers: TransferSettingsFile { max_parallel: Some(500), on_conflict: None },
        ..SettingsFile::default()
    };

    let (settings, warnings) = settings_from_file(file);

    assert_eq!(settings.transfers.max_parallel, 16);
    assert_eq!(warnings, vec!["transfers.max_parallel is capped at 16, using 16".to_string()]);
}

#[test]
fn max_parallel_at_the_cap_is_accepted() {
    let file = SettingsFile {
        transfers: TransferSettingsFile { max_parallel: Some(16), on_conflict: None },
        ..SettingsFile::default()
    };

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert_eq!(settings.transfers.max_parallel, 16);
}

#[test]
fn on_conflict_defaults_to_ask() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert_eq!(settings.transfers.on_conflict, ConflictPolicy::Ask);
}

#[test]
fn on_conflict_accepts_every_policy() {
    for (value, policy) in [
        ("ask", ConflictPolicy::Ask),
        ("overwrite", ConflictPolicy::Overwrite),
        ("skip", ConflictPolicy::Skip),
        ("rename", ConflictPolicy::Rename),
    ] {
        let file = SettingsFile {
            transfers: TransferSettingsFile { max_parallel: None, on_conflict: Some(value.to_string()) },
            ..SettingsFile::default()
        };

        let (settings, warnings) = settings_from_file(file);

        assert!(warnings.is_empty());
        assert_eq!(settings.transfers.on_conflict, policy);
    }
}

#[test]
fn an_unknown_on_conflict_falls_back_to_ask_with_a_warning() {
    let file = SettingsFile {
        transfers: TransferSettingsFile { max_parallel: None, on_conflict: Some("merge".to_string()) },
        ..SettingsFile::default()
    };

    let (settings, warnings) = settings_from_file(file);

    assert_eq!(settings.transfers.on_conflict, ConflictPolicy::Ask);
    assert_eq!(warnings, vec!["unknown transfers.on_conflict \"merge\", using \"ask\"".to_string()]);
}

#[test]
fn the_example_config_parses_without_warnings() {
    let file: SettingsFile = toml::from_str(include_str!("../../../../config/config.example.toml")).unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings, Settings { frontend: settings.frontend.clone(), ..Settings::default() });
}

#[test]
fn edit_settings_default_to_auto_upload_and_no_editor() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert_eq!(settings.edit, EditSettings { auto_upload: true, editor: None, compare_limit_mib: 1 });
}

#[test]
fn edit_settings_are_read_from_the_file() {
    let file: SettingsFile = toml::from_str("[edit]\nauto_upload = false\neditor = \"code --wait\"\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert_eq!(
        settings.edit,
        EditSettings { auto_upload: false, editor: Some("code --wait".to_string()), compare_limit_mib: 1 }
    );
}

#[test]
fn a_blank_editor_setting_means_unset() {
    let file: SettingsFile = toml::from_str("[edit]\neditor = \"   \"\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert_eq!(settings.edit.editor, None);
    assert!(settings.edit.auto_upload);
}

#[test]
fn an_edit_setting_of_the_wrong_type_does_not_parse() {
    assert!(toml::from_str::<SettingsFile>("[edit]\nauto_upload = \"yes\"\n").is_err());
    assert!(toml::from_str::<SettingsFile>("[edit]\neditor = 3\n").is_err());
}

#[test]
fn compare_limit_defaults_to_one_mib() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.edit.compare_limit_mib, 1);
}

#[test]
fn compare_limit_accepts_one_and_sixty_four() {
    for mib in [1, 8, 64] {
        let (settings, warnings) = parsed(&format!("[edit]\ncompare_limit_mib = {mib}\n"));

        assert!(warnings.is_empty(), "{mib}: {warnings:?}");
        assert_eq!(settings.edit.compare_limit_mib, mib as u64);
    }
}

#[test]
fn compare_limit_below_one_or_above_sixty_four_warns_and_uses_the_default() {
    for mib in [0, -3, 65] {
        let (settings, warnings) = parsed(&format!("[edit]\ncompare_limit_mib = {mib}\n"));

        assert_eq!(settings.edit.compare_limit_mib, 1, "{mib}");
        assert_eq!(warnings, vec!["edit.compare_limit_mib must be between 1 and 64, using 1".to_string()], "{mib}");
    }
}

#[test]
fn a_compare_limit_of_the_wrong_type_does_not_parse() {
    assert!(toml::from_str::<SettingsFile>("[edit]\ncompare_limit_mib = \"big\"\n").is_err());
    assert!(toml::from_str::<SettingsFile>("[edit]\ncompare_limit_mib = 1.5\n").is_err());
}

#[test]
fn compare_limit_bytes_is_mebibytes() {
    let settings = EditSettings { compare_limit_mib: 3, ..EditSettings::default() };

    assert_eq!(settings.compare_limit_bytes(), 3 * 1024 * 1024);
}

#[test]
fn the_terminal_command_is_unset_by_default() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert_eq!(settings.terminal, TerminalSettings { command: None, embedded: true });
}

#[test]
fn the_terminal_command_is_read_from_the_file_and_trimmed() {
    let file: SettingsFile = toml::from_str("[terminal]\ncommand = \"  kitty --single-instance  \"\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert_eq!(settings.terminal.command.as_deref(), Some("kitty --single-instance"));
}

#[test]
fn a_blank_terminal_command_means_unset() {
    let file: SettingsFile = toml::from_str("[terminal]\ncommand = \"   \"\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert_eq!(settings.terminal.command, None);
}

#[test]
fn a_terminal_command_of_the_wrong_type_does_not_parse() {
    assert!(toml::from_str::<SettingsFile>("[terminal]\ncommand = 3\n").is_err());
}

#[test]
fn the_terminal_table_is_not_left_in_the_front_end_settings() {
    let file: SettingsFile = toml::from_str("[terminal]\ncommand = \"xterm\"\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(!settings.frontend.contains_key("terminal"));
}

fn parsed(text: &str) -> (Settings, Vec<String>) {
    settings_from_file(toml::from_str(text).unwrap())
}

#[test]
fn a_file_without_an_update_table_gets_the_defaults_and_no_warning() {
    let (settings, warnings) =
        parsed("[panel]\nshow_hidden = true\n[transfers]\nmax_parallel = 2\n[edit]\nauto_upload = false\n");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.update, UpdateSettings { mode: UpdateMode::Auto, interval_hours: 24 });
}

#[test]
fn each_mode_is_read() {
    for (text, expected) in [("auto", UpdateMode::Auto), ("notify", UpdateMode::Notify), ("off", UpdateMode::Off)] {
        let (settings, warnings) = parsed(&format!("[update]\nmode = \"{text}\"\n"));

        assert!(warnings.is_empty(), "{text}: {warnings:?}");
        assert_eq!(settings.update.mode, expected, "{text}");
    }
}

#[test]
fn an_unknown_mode_warns_and_uses_auto() {
    let (settings, warnings) = parsed("[update]\nmode = \"sometimes\"\n");

    assert_eq!(settings.update.mode, UpdateMode::Auto);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("update.mode") && warnings[0].contains("sometimes"), "{warnings:?}");
}

#[test]
fn the_interval_is_read_within_one_to_720() {
    for hours in [1, 24, 168, 720] {
        let (settings, warnings) = parsed(&format!("[update]\ninterval_hours = {hours}\n"));

        assert!(warnings.is_empty(), "{hours}: {warnings:?}");
        assert_eq!(settings.update.interval_hours, hours as u64);
    }
}

#[test]
fn an_interval_below_one_or_above_720_warns_and_uses_24() {
    for hours in [-5, 0, 721, 100_000] {
        let (settings, warnings) = parsed(&format!("[update]\ninterval_hours = {hours}\n"));

        assert_eq!(settings.update.interval_hours, 24, "{hours}");
        assert_eq!(warnings.len(), 1, "{hours}: {warnings:?}");
        assert!(warnings[0].contains("update.interval_hours"), "{warnings:?}");
    }
}

#[test]
fn the_update_table_does_not_leak_into_the_frontend_settings() {
    let (settings, _) = parsed("[update]\nmode = \"off\"\n[keys]\nquit = \"ctrl+q\"\n");

    assert!(settings.frontend.contains_key("keys"));
    assert!(!settings.frontend.contains_key("update"));
}

#[test]
fn search_preview_defaults_to_off() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert!(!settings.search.preview);
    assert!(!Settings::default().search.preview);
}

#[test]
fn search_preview_reads_true_from_the_search_table() {
    let file: SettingsFile = toml::from_str("[search]\npreview = true\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert!(settings.search.preview);
}

#[test]
fn search_preview_false_is_kept() {
    let file: SettingsFile = toml::from_str("[search]\npreview = false\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(!settings.search.preview);
}

#[test]
fn reopening_connections_defaults_to_off() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert_eq!(settings.startup.reopen, ReopenMode::Off);
    assert_eq!(Settings::default().startup.reopen, ReopenMode::Off);
    assert_eq!(ReopenMode::default(), ReopenMode::Off);
}

#[test]
fn every_reopen_mode_is_read_from_the_startup_table() {
    for (text, expected) in [("off", ReopenMode::Off), ("ask", ReopenMode::Ask), ("auto", ReopenMode::Auto)] {
        let file: SettingsFile = toml::from_str(&format!("[startup]\nreopen = \"{text}\"\n")).unwrap();

        let (settings, warnings) = settings_from_file(file);

        assert!(warnings.is_empty(), "{text}: {warnings:?}");
        assert_eq!(settings.startup.reopen, expected, "{text}");
    }
}

#[test]
fn an_unknown_reopen_mode_warns_and_falls_back_to_off() {
    let file: SettingsFile = toml::from_str("[startup]\nreopen = \"always\"\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert_eq!(settings.startup.reopen, ReopenMode::Off);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("startup.reopen") && warnings[0].contains("always"), "{warnings:?}");
}

#[test]
fn the_startup_table_does_not_leak_into_the_frontend_settings() {
    let file: SettingsFile = toml::from_str("[startup]\nreopen = \"ask\"\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(settings.frontend.is_empty(), "{:?}", settings.frontend);
}

#[test]
fn reopen_modes_name_themselves_the_way_the_config_file_does() {
    for (mode, name) in [(ReopenMode::Off, "off"), (ReopenMode::Ask, "ask"), (ReopenMode::Auto, "auto")] {
        assert_eq!(mode.id(), name);
    }
}

#[test]
fn reconnecting_defaults_to_off() {
    let (settings, warnings) = settings_from_file(SettingsFile::default());

    assert!(warnings.is_empty());
    assert!(!settings.connection.reconnect);
    assert!(!Settings::default().connection.reconnect);
}

#[test]
fn reconnecting_reads_true_from_the_connection_table() {
    let file: SettingsFile = toml::from_str("[connection]\nreconnect = true\n").unwrap();

    let (settings, warnings) = settings_from_file(file);

    assert!(warnings.is_empty());
    assert!(settings.connection.reconnect);
}

#[test]
fn reconnecting_false_is_kept() {
    let file: SettingsFile = toml::from_str("[connection]\nreconnect = false\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(!settings.connection.reconnect);
}

#[test]
fn the_connection_table_is_not_passed_on_to_the_front_ends() {
    let file: SettingsFile = toml::from_str("[connection]\nreconnect = true\n").unwrap();

    let (settings, _) = settings_from_file(file);

    assert!(!settings.frontend.contains_key("connection"));
}

#[test]
fn settings_from_file_accepts_every_sort_key_by_its_label() {
    for key in SortKey::ALL {
        let file = SettingsFile {
            panel: PanelSettingsFile { show_hidden: None, sort_key: Some(key.label().to_string()), sort_order: None },
            ..SettingsFile::default()
        };

        let (settings, warnings) = settings_from_file(file);

        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(settings.panel.sort.key, key);
    }
}

#[test]
fn the_language_is_automatic_by_default() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty());
    assert_eq!(settings.language, None);
    assert_eq!(Settings::default().language, None);
}

#[test]
fn a_known_language_is_read_from_the_general_table() {
    let (settings, warnings) = parsed("[general]\nlanguage = \"el\"\n");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.language.as_deref(), Some("el"));
}

#[test]
fn auto_and_blank_mean_the_language_of_the_environment() {
    for text in ["auto", "", "  AUTO "] {
        let (settings, warnings) = parsed(&format!("[general]\nlanguage = \"{text}\"\n"));

        assert!(warnings.is_empty(), "{text:?}: {warnings:?}");
        assert_eq!(settings.language, None, "{text:?}");
    }
}

#[test]
fn an_unknown_language_warns_and_stays_automatic() {
    let (settings, warnings) = parsed("[general]\nlanguage = \"klingon\"\n");

    assert_eq!(settings.language, None);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("general.language") && warnings[0].contains("klingon"), "{warnings:?}");
}

#[test]
fn the_general_table_does_not_leak_into_the_frontend_settings() {
    let (settings, _) = parsed("[general]\nlanguage = \"el\"\n");

    assert!(!settings.frontend.contains_key("general"));
}

#[test]
fn the_refresh_tables_do_not_leak_into_the_frontend_settings() {
    let (settings, _) =
        parsed("[refresh.health]\nauto = true\n[refresh.ports]\ninterval_seconds = 30\n[keys]\nquit = \"ctrl+q\"\n");

    assert!(settings.refresh.health.auto);
    assert!(settings.frontend.contains_key("keys"));
    assert!(!settings.frontend.contains_key("refresh"), "{:?}", settings.frontend);
}

#[test]
fn search_limits_default_to_sixteen_levels_and_a_thousand_results() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((settings.search.max_depth, settings.search.max_results), (16, 1000));
    assert_eq!(Settings::default().search, settings.search);
}

#[test]
fn search_limits_accept_their_smallest_and_largest_values() {
    for (depth, results) in [(1, 10), (16, 1000), (64, 10000)] {
        let (settings, warnings) = parsed(&format!("[search]\nmax_depth = {depth}\nmax_results = {results}\n"));

        assert!(warnings.is_empty(), "{depth} {results}: {warnings:?}");
        assert_eq!((settings.search.max_depth, settings.search.max_results), (depth, results));
    }
}

#[test]
fn a_search_depth_out_of_range_warns_and_uses_the_default() {
    for depth in [0, -1, 65] {
        let (settings, warnings) = parsed(&format!("[search]\nmax_depth = {depth}\n"));

        assert_eq!(settings.search.max_depth, 16, "{depth}");
        assert_eq!(warnings, vec!["search.max_depth must be between 1 and 64, using 16".to_string()], "{depth}");
    }
}

#[test]
fn a_search_result_count_out_of_range_warns_and_uses_the_default() {
    for results in [0, 9, 10001] {
        let (settings, warnings) = parsed(&format!("[search]\nmax_results = {results}\n"));

        assert_eq!(settings.search.max_results, 1000, "{results}");
        assert_eq!(
            warnings,
            vec!["search.max_results must be between 10 and 10000, using 1000".to_string()],
            "{results}"
        );
    }
}

#[test]
fn one_bad_search_limit_leaves_the_other_alone() {
    let (settings, warnings) = parsed("[search]\nmax_depth = 99\nmax_results = 50\n");

    assert_eq!((settings.search.max_depth, settings.search.max_results), (16, 50));
    assert_eq!(warnings.len(), 1);
}

#[test]
fn search_limits_of_the_wrong_type_do_not_parse() {
    assert!(toml::from_str::<SettingsFile>("[search]\nmax_depth = \"deep\"\n").is_err());
    assert!(toml::from_str::<SettingsFile>("[search]\nmax_results = 1.5\n").is_err());
}

#[test]
fn the_built_in_terminal_is_on_unless_the_file_turns_it_off() {
    let off: SettingsFile = toml::from_str("[terminal]\nembedded = false\n").unwrap();
    let on: SettingsFile = toml::from_str("[terminal]\nembedded = true\n").unwrap();

    assert!(!settings_from_file(off).0.terminal.embedded);
    assert!(settings_from_file(on).0.terminal.embedded);
}

#[test]
fn the_built_in_terminal_flag_of_the_wrong_type_does_not_parse() {
    assert!(toml::from_str::<SettingsFile>("[terminal]\nembedded = \"yes\"\n").is_err());
}

#[test]
fn refresh_defaults_to_off_and_ten_seconds_for_every_tab() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty(), "{warnings:?}");
    let expected = RefreshSetting { auto: false, interval_seconds: 10 };
    assert_eq!(settings.refresh, RefreshSettings { health: expected, services: expected, ports: expected });
    assert_eq!(RefreshSetting::default(), expected);
}

#[test]
fn refresh_reads_each_tab_independently() {
    let (settings, warnings) = parsed(
        "[refresh.health]\ninterval_seconds = 5\n\n[refresh.services]\nauto = true\ninterval_seconds = 60\n\n[refresh.ports]\ninterval_seconds = 300\n",
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.refresh.health, RefreshSetting { auto: false, interval_seconds: 5 });
    assert_eq!(settings.refresh.services, RefreshSetting { auto: true, interval_seconds: 60 });
    assert_eq!(settings.refresh.ports, RefreshSetting { auto: false, interval_seconds: 300 });
}

#[test]
fn refresh_interval_outside_2_to_300_warns_and_uses_that_tabs_default_only() {
    for seconds in [0, 1, 301, -1] {
        let (settings, warnings) = parsed(&format!(
            "[refresh.health]\ninterval_seconds = 30\n\n[refresh.ports]\ninterval_seconds = {seconds}\nauto = true\n\n[refresh.services]\ninterval_seconds = 120\n"
        ));

        assert_eq!(settings.refresh.ports, RefreshSetting { auto: true, interval_seconds: 10 }, "{seconds}");
        assert_eq!(settings.refresh.health.interval_seconds, 30, "{seconds}");
        assert_eq!(settings.refresh.services.interval_seconds, 120, "{seconds}");
        assert_eq!(
            warnings,
            vec!["refresh.ports.interval_seconds must be between 2 and 300, using 10".to_string()],
            "{seconds}"
        );
    }
}

#[test]
fn a_wrongly_typed_refresh_value_warns_and_uses_the_default() {
    let (settings, warnings) = parsed(
        "[refresh.health]\ninterval_seconds = \"x\"\nauto = \"yes\"\n\n[refresh.services]\ninterval_seconds = 1.5\n\n[refresh.ports]\nauto = true\ninterval_seconds = 20\n",
    );

    assert_eq!(settings.refresh.health, RefreshSetting { auto: false, interval_seconds: 10 });
    assert_eq!(settings.refresh.services, RefreshSetting { auto: false, interval_seconds: 10 });
    assert_eq!(settings.refresh.ports, RefreshSetting { auto: true, interval_seconds: 20 });
    assert_eq!(
        warnings,
        vec![
            "refresh.health.auto must be true or false, using false".to_string(),
            "refresh.health.interval_seconds must be a whole number, using 10".to_string(),
            "refresh.services.interval_seconds must be a whole number, using 10".to_string(),
        ]
    );
}

#[test]
fn logs_default_to_twenty_thousand_lines_and_five_hundred_initial() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.logs, LogsSettings { max_lines: 20000, initial_lines: 500 });
    assert_eq!(LogsSettings::default(), settings.logs);
    assert_eq!(LOGS_MAX_LINES_RANGE, 1000..=200000);
    assert_eq!(LOGS_INITIAL_LINES_RANGE, 0..=5000);
}

#[test]
fn logs_read_valid_values_including_the_range_ends() {
    for (max_lines, initial_lines) in [(1000, 0), (200000, 5000), (50000, 1200)] {
        let (settings, warnings) =
            parsed(&format!("[logs]\nmax_lines = {max_lines}\ninitial_lines = {initial_lines}\n"));

        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(settings.logs, LogsSettings { max_lines, initial_lines });
    }
}

#[test]
fn logs_max_lines_outside_1000_to_200000_warns_and_uses_the_default() {
    for max_lines in [999, 200001, 0, -5] {
        let (settings, warnings) = parsed(&format!("[logs]\nmax_lines = {max_lines}\ninitial_lines = 100\n"));

        assert_eq!(settings.logs, LogsSettings { max_lines: 20000, initial_lines: 100 }, "{max_lines}");
        assert_eq!(
            warnings,
            vec!["logs.max_lines must be between 1000 and 200000, using 20000".to_string()],
            "{max_lines}"
        );
    }
}

#[test]
fn logs_initial_lines_outside_0_to_5000_warns_and_uses_the_default() {
    for initial_lines in [5001, -1] {
        let (settings, warnings) = parsed(&format!("[logs]\nmax_lines = 3000\ninitial_lines = {initial_lines}\n"));

        assert_eq!(settings.logs, LogsSettings { max_lines: 3000, initial_lines: 500 }, "{initial_lines}");
        assert_eq!(
            warnings,
            vec!["logs.initial_lines must be between 0 and 5000, using 500".to_string()],
            "{initial_lines}"
        );
    }
}

#[test]
fn a_wrongly_typed_logs_value_warns_and_uses_that_keys_default_only() {
    let (settings, warnings) = parsed("[logs]\nmax_lines = \"many\"\ninitial_lines = 7\n");

    assert_eq!(settings.logs, LogsSettings { max_lines: 20000, initial_lines: 7 });
    assert_eq!(warnings, vec!["logs.max_lines must be a whole number, using 20000".to_string()]);

    let (settings, warnings) = parsed("[logs]\nmax_lines = 4000\ninitial_lines = 1.5\n");

    assert_eq!(settings.logs, LogsSettings { max_lines: 4000, initial_lines: 500 });
    assert_eq!(warnings, vec!["logs.initial_lines must be a whole number, using 500".to_string()]);
}

#[test]
fn the_logs_table_does_not_leak_into_the_frontend_settings() {
    let (settings, _) = parsed("[logs]\nmax_lines = 3000\n[keys]\nquit = \"ctrl+q\"\n");

    assert_eq!(settings.logs.max_lines, 3000);
    assert!(settings.frontend.contains_key("keys"));
    assert!(!settings.frontend.contains_key("logs"), "{:?}", settings.frontend);
}

#[test]
fn the_example_config_documents_both_logs_keys() {
    let example = include_str!("../../../../config/config.example.toml");

    assert!(example.contains("\n[logs]\n"));
    assert!(example.contains("\nmax_lines = 20000\n"));
    assert!(example.contains("\ninitial_lines = 500\n"));
}

#[test]
fn a_file_without_a_redaction_table_has_no_extra_paths_and_no_warning() {
    let (settings, warnings) = parsed("[panel]\nshow_hidden = true\n");

    assert_eq!(settings.redaction, RedactionSettings::default());
    assert!(settings.redaction.never_send_paths.is_empty());
    assert!(settings.redaction.hosts.is_empty());
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn the_global_and_per_connection_path_lists_are_read() {
    let (settings, warnings) = parsed(
        "[redaction]\nnever_send_paths = [\"**/*.vault\", \" /etc/shadow \"]\n\
         [redaction.hosts.prod-1]\nnever_send_paths = [\"/srv/secret/**\"]\n\
         [redaction.hosts.\"db host\"]\nnever_send_paths = []\n",
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.redaction.never_send_paths, vec!["**/*.vault".to_string(), "/etc/shadow".to_string()]);
    assert_eq!(settings.redaction.hosts["prod-1"], vec!["/srv/secret/**".to_string()]);
    assert!(settings.redaction.hosts["db host"].is_empty());
}

#[test]
fn blank_entries_are_dropped_from_a_path_list() {
    let (settings, warnings) = parsed("[redaction]\nnever_send_paths = [\"\", \"  \", \"*.key\"]\n");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.redaction.never_send_paths, vec!["*.key".to_string()]);
}

#[test]
fn a_global_list_that_is_not_a_list_of_text_warns_and_is_ignored() {
    for value in ["\"*.key\"", "5", "[1, 2]", "[\"a\", 3]"] {
        let (settings, warnings) = parsed(&format!("[redaction]\nnever_send_paths = {value}\n"));

        assert!(settings.redaction.never_send_paths.is_empty(), "{value}");
        assert_eq!(
            warnings,
            vec!["redaction.never_send_paths must be a list of text, using none".to_string()],
            "{value}"
        );
    }
}

#[test]
fn a_bad_connection_list_only_loses_that_connection() {
    let (settings, warnings) = parsed(
        "[redaction.hosts.a]\nnever_send_paths = \"oops\"\n[redaction.hosts.b]\nnever_send_paths = [\"/b/**\"]\n",
    );

    assert!(settings.redaction.hosts["a"].is_empty());
    assert_eq!(settings.redaction.hosts["b"], vec!["/b/**".to_string()]);
    assert_eq!(warnings, vec!["redaction.hosts.a.never_send_paths must be a list of text, using none".to_string()]);
}

#[test]
fn hosts_that_is_not_a_table_or_has_a_non_table_entry_warns_and_is_ignored() {
    let (settings, warnings) = parsed("[redaction]\nhosts = 3\n");
    assert!(settings.redaction.hosts.is_empty());
    assert_eq!(warnings, vec!["redaction.hosts must be a table of connections, ignoring it".to_string()]);

    let (settings, warnings) = parsed("[redaction.hosts]\nweb = \"x\"\n");
    assert!(settings.redaction.hosts.is_empty());
    assert_eq!(warnings, vec!["redaction.hosts.web must be a table, ignoring it".to_string()]);
}

#[test]
fn the_redaction_table_is_not_left_in_the_frontend_settings() {
    let (settings, _) = parsed("[redaction]\nnever_send_paths = [\"*.key\"]\n");

    assert!(!settings.frontend.contains_key("redaction"));
}

#[test]
fn agent_defaults_match_the_spec() {
    let (settings, warnings) = parsed("");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.agent, AgentSettings::default());
    assert_eq!(settings.agent.provider, ProviderKind::Anthropic.into());
    assert_eq!(settings.agent.model, "");
    assert_eq!(settings.agent.max_turns, 20);
    assert_eq!(settings.agent.context_limit, 150_000);
    assert_eq!(settings.agent.output_budget, 50_000);
    assert_eq!(settings.agent.run_timeout_secs, 600);
    assert_eq!(settings.agent.tool_result_bytes, 48 * 1024);
}

#[test]
fn the_default_settings_build_the_agent_default_config_with_the_default_agent_model() {
    let config = AgentSettings::default().config();

    assert_eq!(config, AgentConfig { model: "claude-sonnet-5-5".to_string(), ..AgentConfig::default() });
}

#[test]
fn a_full_agent_table_loads() {
    let (settings, warnings) = parsed(
        "[agent]\nprovider = \"openai\"\nmodel = \" gpt-test \"\nmax_turns = 5\ncontext_limit = 90000\n\
         output_budget = 12000\nrun_timeout_secs = 90\ntool_result_bytes = 2048\n",
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        settings.agent,
        AgentSettings {
            commands: Default::default(),
            provider: ProviderKind::OpenAi.into(),
            model: "gpt-test".to_string(),
            max_turns: 5,
            context_limit: 90_000,
            output_budget: 12_000,
            run_timeout_secs: 90,
            tool_result_bytes: 2048,
            policies: Default::default(),
        }
    );
    let config = settings.agent.config();
    assert_eq!(config.model, "gpt-test");
    assert_eq!(config.max_turns, 5);
    assert_eq!(config.context_limit, 90_000);
    assert_eq!(config.output_budget, 12_000);
    assert_eq!(config.run_timeout, std::time::Duration::from_secs(90));
    assert_eq!(config.tool_result_bytes, 2048);
    assert_eq!(config.max_output_tokens, AgentConfig::default().max_output_tokens);
    assert_eq!(config.parallel_tools, AgentConfig::default().parallel_tools);
}

#[test]
fn the_effective_model_is_the_setting_or_the_provider_default() {
    assert_eq!(default_agent_model(ProviderKind::Anthropic), "claude-sonnet-5-5");
    assert_eq!(default_agent_model(ProviderKind::OpenAi), "");

    let anthropic = AgentSettings::default();
    assert_eq!(anthropic.effective_model(), "claude-sonnet-5-5");
    let named = AgentSettings { model: "claude-other".to_string(), ..AgentSettings::default() };
    assert_eq!(named.effective_model(), "claude-other");
    let openai = AgentSettings { provider: ProviderKind::OpenAi.into(), ..AgentSettings::default() };
    assert_eq!(openai.effective_model(), "");
    assert_eq!(openai.config().model, "");
}

#[test]
fn a_blank_model_means_unset() {
    let (settings, warnings) = parsed("[agent]\nmodel = \"   \"\n");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.agent.model, "");
}

#[test]
fn an_unknown_provider_name_warns_and_keeps_the_default() {
    let (settings, warnings) = parsed("[agent]\nprovider = \"gemini\"\nmax_turns = 7\n");

    assert_eq!(settings.agent.provider, ProviderKind::Anthropic.into());
    assert_eq!(settings.agent.max_turns, 7);
    assert_eq!(warnings, vec!["Unknown agent.provider \"gemini\", using \"anthropic\"".to_string()]);
}

#[test]
fn a_provider_name_is_trimmed_and_case_insensitive() {
    for name in ["OpenAI", " openai ", "OPENAI"] {
        let (settings, warnings) = parsed(&format!("[agent]\nprovider = \"{name}\"\n"));

        assert!(warnings.is_empty(), "{name:?}: {warnings:?}");
        assert_eq!(settings.agent.provider, ProviderKind::OpenAi.into(), "{name:?}");
    }
}

#[test]
fn zero_or_absurd_limits_warn_and_fall_back() {
    let defaults = AgentSettings::default();
    let cases = [
        ("max_turns", "0"),
        ("max_turns", "1001"),
        ("max_turns", "-3"),
        ("context_limit", "0"),
        ("context_limit", "10000001"),
        ("output_budget", "0"),
        ("output_budget", "10000001"),
        ("run_timeout_secs", "0"),
        ("run_timeout_secs", "86401"),
        ("tool_result_bytes", "0"),
        ("tool_result_bytes", "1048577"),
    ];
    for (key, value) in cases {
        let (settings, warnings) = parsed(&format!("[agent]\n{key} = {value}\n"));

        assert_eq!(settings.agent, defaults, "{key} = {value}");
        assert_eq!(warnings.len(), 1, "{key} = {value}: {warnings:?}");
        assert!(warnings[0].starts_with(&format!("agent.{key} must be between 1 and ")), "{warnings:?}");
    }
}

#[test]
fn the_edges_of_every_limit_are_accepted() {
    let (settings, warnings) = parsed(
        "[agent]\nmax_turns = 1\ncontext_limit = 10000000\noutput_budget = 1\nrun_timeout_secs = 86400\n\
         tool_result_bytes = 1048576\n",
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.agent.max_turns, 1);
    assert_eq!(settings.agent.context_limit, 10_000_000);
    assert_eq!(settings.agent.output_budget, 1);
    assert_eq!(settings.agent.run_timeout_secs, 86_400);
    assert_eq!(settings.agent.tool_result_bytes, 1_048_576);
}

#[test]
fn a_limit_that_is_not_a_whole_number_warns_and_falls_back() {
    for value in ["\"many\"", "2.5", "true"] {
        let (settings, warnings) = parsed(&format!("[agent]\nmax_turns = {value}\n"));

        assert_eq!(settings.agent.max_turns, 20, "{value}");
        assert_eq!(warnings, vec!["agent.max_turns must be a whole number, using 20".to_string()], "{value}");
    }
}

#[test]
fn one_bad_limit_does_not_disturb_the_others() {
    let (settings, warnings) = parsed("[agent]\nmax_turns = 0\noutput_budget = 4000\n");

    assert_eq!(settings.agent.max_turns, 20);
    assert_eq!(settings.agent.output_budget, 4000);
    assert_eq!(warnings.len(), 1);
}

#[test]
fn the_agent_table_is_not_left_in_the_frontend_settings() {
    let (settings, _) = parsed("[agent]\nmax_turns = 3\n[gui]\ntheme = \"dark\"\n");

    assert!(!settings.frontend.contains_key("agent"));
    assert!(settings.frontend.contains_key("gui"));
}

#[test]
fn agent_settings_round_trip_through_a_save() {
    let original = "# mine\n[agent]\nprovider = \"openai\"\nmodel = \"gpt-test\"\nmax_turns = 9\nfuture_option = 1\n\n\
                    [gui.keys]\nquit = \"ctrl+q\"\n";
    let edit =
        crate::config::file_edit::Edit::SetKey { action: "palette".to_string(), chords: vec!["ctrl+o".to_string()] };

    let saved = crate::config::file_edit::apply(original, &edit).unwrap();

    assert!(saved.contains("future_option = 1"), "{saved}");
    assert!(saved.contains("# mine"), "{saved}");
    let (before, before_warnings) = parsed(original);
    let (after, after_warnings) = parsed(&saved);
    assert_eq!(after.agent, before.agent);
    assert_eq!(after.agent.provider, ProviderKind::OpenAi.into());
    assert_eq!(after.agent.max_turns, 9);
    assert!(before_warnings.is_empty() && after_warnings.is_empty());
}

#[test]
fn the_example_config_documents_the_agent_table() {
    let example = include_str!("../../../../config/config.example.toml");

    assert!(example.contains("[agent]"));
    for key in
        ["provider", "model", "max_turns", "context_limit", "output_budget", "run_timeout_secs", "tool_result_bytes"]
    {
        assert!(example.contains(&format!("{key} = ")), "{key}");
    }
}

#[test]
fn a_provider_or_model_that_is_not_text_warns_and_keeps_every_other_setting() {
    for key in ["provider", "model"] {
        for value in ["3", "true", "[\"a\"]", "{ x = 1 }", "2.5"] {
            let (settings, warnings) = parsed(&format!(
                "[panel]\nshow_hidden = true\n[logs]\nmax_lines = 5000\n[agent]\n{key} = {value}\nmax_turns = 7\n"
            ));

            assert_eq!(settings.agent.provider, ProviderKind::Anthropic.into(), "{key} = {value}");
            assert_eq!(settings.agent.model, "", "{key} = {value}");
            assert_eq!(settings.agent.max_turns, 7, "{key} = {value}");
            assert!(settings.panel.show_hidden, "{key} = {value}");
            assert_eq!(settings.logs.max_lines, 5000, "{key} = {value}");
            assert_eq!(warnings, vec![format!("agent.{key} must be text, using the default")], "{key} = {value}");
        }
    }
}

#[test]
fn a_valid_provider_alongside_a_bad_model_keeps_the_provider() {
    let (settings, warnings) = parsed("[agent]\nprovider = \"openai\"\nmodel = 5\n");

    assert_eq!(settings.agent.provider, ProviderKind::OpenAi.into());
    assert_eq!(settings.agent.model, "");
    assert_eq!(warnings, vec!["agent.model must be text, using the default".to_string()]);
}

#[test]
fn agent_provider_and_model_edits_round_trip_through_the_settings_parser() {
    use crate::config::file_edit::{Edit, apply};

    let text = "[agent]\n# keep me\nmax_turns = 5\n";
    let text = apply(text, &Edit::SetAgentProvider(ProviderKind::OpenAi.into())).unwrap();
    let text = apply(&text, &Edit::SetAgentModel(Some(" gpt-test ".to_string()))).unwrap();

    let (settings, warnings) = parsed(&text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.agent.provider, ProviderKind::OpenAi.into());
    assert_eq!(settings.agent.model, "gpt-test");
    assert_eq!(settings.agent.max_turns, 5);
    assert!(text.contains("# keep me"));

    for removing in [None, Some("   ".to_string())] {
        let cleared = apply(&text, &Edit::SetAgentModel(removing)).unwrap();
        assert!(!cleared.contains("model"), "{cleared}");
    }
}

#[test]
fn a_compatible_server_keeps_the_case_of_its_name() {
    let (settings, warnings) = parsed("[agent]\nprovider = \" Compatible:MyGate \"\n");

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.agent.provider.to_string(), "compatible:MyGate");
}

#[test]
fn policies_are_read_and_a_damaged_one_always_asks() {
    let (settings, warnings) = parsed(
        "[agent.policies.\"Web servers\"]\nmode = \"auto\"\ndeny_commands = [\"reboot\"]\n\
         [agent.policies.broken]\nmode = \"yolo\"\n\
         [agent.policies.listless]\nmode = \"allow\"\ndeny_commands = 3\n",
    );

    let policies = &settings.agent.policies;
    assert_eq!(policies["Web servers"].mode, crate::AgentMode::Auto);
    assert_eq!(policies["Web servers"].rules.deny, ["reboot"]);
    assert_eq!(policies["broken"].mode, crate::AgentMode::Ask);
    assert_eq!(policies["listless"].mode, crate::AgentMode::Ask);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[test]
fn the_lock_is_off_with_five_minutes_until_the_file_says_otherwise() {
    let (settings, warnings) = parsed("");
    assert!(warnings.is_empty());
    assert_eq!(settings.lock, crate::LockSettings { enabled: false, idle_minutes: 5 });

    let (settings, warnings) = parsed("[lock]\nenabled = true\nidle_minutes = 15\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.lock, crate::LockSettings { enabled: true, idle_minutes: 15 });
}

#[test]
fn a_lock_timeout_out_of_range_falls_back_with_a_warning() {
    for text in ["0", "241", "-3"] {
        let (settings, warnings) = parsed(&format!("[lock]\nenabled = true\nidle_minutes = {text}\n"));
        assert_eq!(settings.lock.idle_minutes, 5, "{text}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }
}

use crate::config::{RefreshTab, UpdateMode};

use super::{Edit, apply, save};

const FIXTURE: &str = "# my settings\n\n[panel]\nshow_hidden = true # keep\n\n[keys.global]\nquit = \"ctrl+q\"\n";

fn set_key(action: &str, chords: &[&str]) -> Edit {
    Edit::SetKey { action: action.to_string(), chords: chords.iter().map(|chord| chord.to_string()).collect() }
}

fn reset_key(action: &str) -> Edit {
    Edit::ResetKey { action: action.to_string() }
}

#[test]
fn set_key_creates_gui_keys_in_an_empty_file() {
    let written = apply("", &set_key("palette", &["ctrl+o"])).unwrap();

    assert_eq!(written, "[gui.keys]\npalette = \"ctrl+o\"\n");
}

#[test]
fn set_key_with_two_chords_writes_an_array() {
    let written = apply("", &set_key("move_down", &["down", "j"])).unwrap();

    assert_eq!(written, "[gui.keys]\nmove_down = [\"down\", \"j\"]\n");
}

#[test]
fn set_key_without_a_chord_is_refused() {
    let refused = apply(FIXTURE, &set_key("palette", &[])).unwrap_err();

    assert!(refused.contains("at least one"), "{refused}");
}

#[test]
fn set_key_keeps_comments_blank_lines_and_other_tables_byte_for_byte() {
    let written = apply(FIXTURE, &set_key("palette", &["ctrl+o"])).unwrap();

    assert!(written.starts_with(FIXTURE), "{written}");
    assert_eq!(written[FIXTURE.len()..].trim(), "[gui.keys]\npalette = \"ctrl+o\"");
}

#[test]
fn set_key_replaces_an_existing_value_in_place() {
    let before = "[gui]\n# keep this\nother = 1\n\n[gui.keys]\n# open it\npalette = \"ctrl+p\" # was the default\nquit = \"ctrl+q\"\n";

    let written = apply(before, &set_key("palette", &["ctrl+o"])).unwrap();

    assert_eq!(
        written,
        "[gui]\n# keep this\nother = 1\n\n[gui.keys]\n# open it\npalette = \"ctrl+o\" # was the default\nquit = \"ctrl+q\"\n"
    );
}

#[test]
fn set_key_adds_beside_the_keys_that_are_already_there() {
    let before = "[gui.keys]\nquit = \"ctrl+q\"\n";

    let written = apply(before, &set_key("palette", &["ctrl+o"])).unwrap();

    assert_eq!(written, "[gui.keys]\nquit = \"ctrl+q\"\npalette = \"ctrl+o\"\n");
}

#[test]
fn set_key_writes_into_an_inline_gui_table() {
    let written = apply("gui = { keys = { quit = \"ctrl+q\" } }\n", &set_key("palette", &["ctrl+o"])).unwrap();

    let parsed: toml::Table = written.parse().unwrap();
    let keys = parsed["gui"]["keys"].as_table().unwrap();
    assert_eq!(keys["palette"].as_str(), Some("ctrl+o"));
    assert_eq!(keys["quit"].as_str(), Some("ctrl+q"));
}

#[test]
fn reset_key_removes_it_and_prunes_empty_tables() {
    let written = apply("[gui.keys]\npalette = \"ctrl+o\"\n", &reset_key("palette")).unwrap();

    assert_eq!(written, "");
}

#[test]
fn reset_key_keeps_the_gui_table_when_it_holds_other_settings() {
    let before = "[gui]\ntheme = \"x\"\n\n[gui.keys]\npalette = \"ctrl+o\"\n";

    let written = apply(before, &reset_key("palette")).unwrap();

    assert_eq!(written.parse::<toml::Table>().unwrap(), "[gui]\ntheme = \"x\"\n".parse::<toml::Table>().unwrap());
    assert!(!written.contains("keys"), "{written}");
}

#[test]
fn reset_key_keeps_other_keys() {
    let before = "[gui.keys]\npalette = \"ctrl+o\"\nquit = \"ctrl+q\"\n";

    let written = apply(before, &reset_key("palette")).unwrap();

    assert_eq!(written, "[gui.keys]\nquit = \"ctrl+q\"\n");
}

#[test]
fn reset_key_on_a_missing_key_changes_nothing() {
    for before in ["", FIXTURE, "[gui]\n", "[gui.keys]\n", "[gui.keys]\nquit = \"ctrl+q\"\n"] {
        assert_eq!(apply(before, &reset_key("palette")).unwrap(), before);
    }
}

#[test]
fn set_editor_writes_and_none_removes_it() {
    let written = apply("", &Edit::SetEditor(Some("code --wait".to_string()))).unwrap();
    assert_eq!(written, "[edit]\neditor = \"code --wait\"\n");

    assert_eq!(apply(&written, &Edit::SetEditor(None)).unwrap(), "");

    let kept = apply("[edit]\nauto_upload = false\neditor = \"vi\"\n", &Edit::SetEditor(None)).unwrap();
    assert_eq!(kept, "[edit]\nauto_upload = false\n");
}

#[test]
fn set_compare_limit_writes_it_under_edit_and_keeps_comments_and_other_keys() {
    let before = "# my notes\n[edit]\nauto_upload = false # keep\n\n[terminal]\ncommand = \"kitty\"\n";

    let written = apply(before, &Edit::SetCompareLimitMib(8)).unwrap();

    assert!(written.contains("# my notes\n[edit]\nauto_upload = false # keep\n"), "{written}");
    assert!(written.contains("compare_limit_mib = 8\n"), "{written}");
    assert!(written.contains("[terminal]\ncommand = \"kitty\"\n"), "{written}");
    assert_eq!(apply(&written, &Edit::SetCompareLimitMib(2)).unwrap().matches("compare_limit_mib").count(), 1);
}

#[test]
fn set_compare_limit_creates_the_edit_table_in_an_empty_file() {
    assert_eq!(apply("", &Edit::SetCompareLimitMib(64)).unwrap(), "[edit]\ncompare_limit_mib = 64\n");
}

#[test]
fn a_blank_editor_removes_it() {
    let written = apply("[edit]\neditor = \"vi\"\n", &Edit::SetEditor(Some("   ".to_string()))).unwrap();

    assert_eq!(written, "");
}

#[test]
fn set_terminal_writes_and_none_removes_it() {
    let written = apply("", &Edit::SetTerminal(Some("kitty --single-instance".to_string()))).unwrap();
    assert_eq!(written, "[terminal]\ncommand = \"kitty --single-instance\"\n");

    assert_eq!(apply(&written, &Edit::SetTerminal(None)).unwrap(), "");
}

#[test]
fn a_blank_terminal_removes_it_and_other_keys_and_comments_stay() {
    let before = "[terminal]\ncommand = \"xterm\"\n\n# my editor\n[edit]\neditor = \"vi\"\n";

    let written = apply(before, &Edit::SetTerminal(Some("  ".to_string()))).unwrap();

    assert_eq!(written, "\n# my editor\n[edit]\neditor = \"vi\"\n");
}

#[test]
fn a_terminal_command_with_backslashes_is_written_so_it_reads_back_the_same() {
    let command = r"C:\Tools\wt.exe new-tab {command}";

    let written = apply("", &Edit::SetTerminal(Some(command.to_string()))).unwrap();

    let table: toml::Table = written.parse().unwrap();
    assert_eq!(table["terminal"]["command"].as_str(), Some(command));
}

#[test]
fn set_search_preview_writes_a_bool_under_search() {
    assert_eq!(apply("", &Edit::SetSearchPreview(true)).unwrap(), "[search]\npreview = true\n");
    assert_eq!(
        apply("[search]\npreview = true\n", &Edit::SetSearchPreview(false)).unwrap(),
        "[search]\npreview = false\n"
    );
}

#[test]
fn set_search_preview_keeps_the_other_tables_and_comments() {
    let kept = apply("# mine\n[edit]\nauto_upload = false\n", &Edit::SetSearchPreview(true)).unwrap();

    assert!(kept.starts_with("# mine\n[edit]\nauto_upload = false\n"), "{kept}");
    assert!(kept.contains("[search]\npreview = true\n"), "{kept}");
}

#[test]
fn set_auto_upload_writes_a_bool() {
    assert_eq!(apply("", &Edit::SetAutoUpload(false)).unwrap(), "[edit]\nauto_upload = false\n");
    assert_eq!(
        apply("[edit]\nauto_upload = false\n", &Edit::SetAutoUpload(true)).unwrap(),
        "[edit]\nauto_upload = true\n"
    );
}

#[test]
fn set_update_mode_writes_each_mode() {
    for (mode, text) in [(UpdateMode::Auto, "auto"), (UpdateMode::Notify, "notify"), (UpdateMode::Off, "off")] {
        let written = apply("", &Edit::SetUpdateMode(mode)).unwrap();

        assert_eq!(written, format!("[update]\nmode = \"{text}\"\n"));
    }
}

#[test]
fn a_syntax_error_is_refused_with_its_position() {
    let refused = apply("[panel]\nshow_hidden = \n", &set_key("palette", &["ctrl+o"])).unwrap_err();

    assert!(refused.starts_with("config.toml has a syntax error (line 2, column "), "{refused}");
}

#[test]
fn a_table_that_is_not_a_table_is_refused() {
    let cases = [
        ("gui = 1\n", Edit::SetKey { action: "palette".to_string(), chords: vec!["ctrl+o".to_string()] }, "[gui]"),
        ("[gui]\nkeys = \"x\"\n", reset_key("palette"), "[gui.keys]"),
        ("[gui]\nkeys = \"x\"\n", set_key("palette", &["ctrl+o"]), "[gui.keys]"),
        ("edit = true\n", Edit::SetAutoUpload(false), "[edit]"),
        ("edit = true\n", Edit::SetEditor(None), "[edit]"),
        ("terminal = true\n", Edit::SetTerminal(None), "[terminal]"),
        ("update = \"auto\"\n", Edit::SetUpdateMode(UpdateMode::Off), "[update]"),
    ];
    for (before, edit, table) in cases {
        let refused = apply(before, &edit).unwrap_err();

        assert_eq!(refused, format!("{table} is not a table"), "{before:?}");
    }
}

#[test]
fn save_writes_through_a_missing_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");

    save(&path, &set_key("palette", &["ctrl+o"])).unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[gui.keys]\npalette = \"ctrl+o\"\n");
}

#[test]
fn save_creates_the_config_folder_when_it_is_missing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("porthmos").join("config.toml");

    save(&path, &Edit::SetAutoUpload(false)).unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[edit]\nauto_upload = false\n");
}

#[test]
fn save_edits_an_existing_file_and_keeps_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");
    std::fs::write(&path, FIXTURE).unwrap();

    save(&path, &Edit::SetUpdateMode(UpdateMode::Notify)).unwrap();

    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.starts_with(FIXTURE), "{written}");
    assert!(written.contains("[update]\nmode = \"notify\""), "{written}");
}

#[test]
fn save_of_a_no_op_does_not_create_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");

    save(&path, &reset_key("palette")).unwrap();

    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn save_keeps_the_permission_bits_of_an_existing_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");
    std::fs::write(&path, FIXTURE).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

    save(&path, &Edit::SetAutoUpload(false)).unwrap();

    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn save_gives_a_new_file_the_usual_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");

    save(&path, &Edit::SetAutoUpload(false)).unwrap();

    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
}

#[cfg(unix)]
#[test]
fn save_to_an_unwritable_folder_returns_a_message_and_writes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let locked = folder.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    let path = locked.join("config.toml");
    let writable_anyway = std::fs::write(locked.join("probe"), b"").is_ok();

    let outcome = save(&path, &Edit::SetAutoUpload(false));

    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    if writable_anyway {
        return;
    }
    let message = outcome.unwrap_err();
    assert!(message.contains("config.toml"), "{message}");
    assert!(!path.exists());
}

#[test]
fn save_refuses_a_broken_file_and_leaves_it_untouched() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");
    let broken = "[panel\nshow_hidden = true\n";
    std::fs::write(&path, broken).unwrap();

    let message = save(&path, &Edit::SetAutoUpload(false)).unwrap_err();

    assert!(message.contains("syntax error"), "{message}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
}

#[test]
fn save_reports_an_unreadable_path_by_name() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config.toml");
    std::fs::create_dir(&path).unwrap();

    let message = save(&path, &Edit::SetAutoUpload(false)).unwrap_err();

    assert!(message.contains("config.toml"), "{message}");
}

#[test]
fn set_reopen_mode_writes_the_mode_name_under_startup() {
    use crate::ReopenMode;
    for (mode, name) in [(ReopenMode::Off, "off"), (ReopenMode::Ask, "ask"), (ReopenMode::Auto, "auto")] {
        assert_eq!(apply("", &Edit::SetReopenMode(mode)).unwrap(), format!("[startup]\nreopen = \"{name}\"\n"));
    }
    assert_eq!(
        apply("[startup]\nreopen = \"ask\"\n", &Edit::SetReopenMode(crate::ReopenMode::Auto)).unwrap(),
        "[startup]\nreopen = \"auto\"\n"
    );
}

#[test]
fn set_reopen_mode_keeps_the_other_tables_and_comments() {
    let kept = apply("# mine\n[edit]\nauto_upload = false\n", &Edit::SetReopenMode(crate::ReopenMode::Ask)).unwrap();

    assert!(kept.starts_with("# mine\n[edit]\nauto_upload = false\n"), "{kept}");
    assert!(kept.contains("[startup]\nreopen = \"ask\"\n"), "{kept}");
}

#[test]
fn set_reconnect_writes_a_bool_under_connection() {
    assert_eq!(apply("", &Edit::SetReconnect(true)).unwrap(), "[connection]\nreconnect = true\n");
    assert_eq!(
        apply("[connection]\nreconnect = true\n", &Edit::SetReconnect(false)).unwrap(),
        "[connection]\nreconnect = false\n"
    );
}

#[test]
fn set_reconnect_keeps_the_other_tables_and_comments() {
    let kept = apply("# mine\n[edit]\nauto_upload = false\n", &Edit::SetReconnect(true)).unwrap();

    assert!(kept.starts_with("# mine\n[edit]\nauto_upload = false\n"), "{kept}");
    assert!(kept.contains("[connection]\nreconnect = true\n"), "{kept}");
}

#[test]
fn the_lock_edits_write_their_own_table() {
    let text = apply("", &Edit::SetLockEnabled(true)).unwrap();
    let text = apply(&text, &Edit::SetLockIdleMinutes(30)).unwrap();
    assert_eq!(text, "[lock]\nenabled = true\nidle_minutes = 30\n");
}

mod theme_base {
    use crate::theme::ThemeBase;

    use super::{Edit, apply};

    const THEME: &str = "# my colours\n[colors]\nfg = \"#123456\" # keep\n";

    fn set(base: ThemeBase) -> Edit {
        Edit::SetThemeBase(base)
    }

    #[test]
    fn the_base_is_written_as_a_top_level_key_in_an_empty_file() {
        assert_eq!(apply("", &set(ThemeBase::Light)).unwrap(), "base = \"light\"\n");
    }

    #[test]
    fn every_base_is_written_by_its_name() {
        for base in [ThemeBase::Dark, ThemeBase::HighContrast, ThemeBase::Light] {
            assert_eq!(apply("", &set(base)).unwrap(), format!("base = \"{}\"\n", base.name()));
        }
    }

    #[test]
    fn the_base_goes_above_the_colours_table_and_everything_else_is_kept() {
        let written = apply(THEME, &set(ThemeBase::HighContrast)).unwrap();

        let base_at = written.find("base = ").unwrap();
        let colors_at = written.find("[colors]").unwrap();
        assert!(base_at < colors_at, "{written}");
        assert!(written.contains("# my colours") && written.contains("fg = \"#123456\" # keep"), "{written}");
        let (parsed, warnings) = crate::theme::file::parse(&written, None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(parsed.fg, crate::theme::Rgb(0x12, 0x34, 0x56));
        assert_eq!(parsed.bg, crate::theme::ColorScheme::high_contrast().bg);
    }

    #[test]
    fn changing_the_base_replaces_the_line_and_keeps_its_comment() {
        let first = apply("base = \"light\" # my pick\n[colors]\nfg = \"#123456\"\n", &set(ThemeBase::Dark)).unwrap();

        assert_eq!(first, "base = \"dark\" # my pick\n[colors]\nfg = \"#123456\"\n");
    }

    #[test]
    fn writing_the_same_base_twice_changes_nothing() {
        let once = apply(THEME, &set(ThemeBase::Light)).unwrap();

        assert_eq!(apply(&once, &set(ThemeBase::Light)).unwrap(), once);
    }

    #[test]
    fn a_syntax_error_names_theme_toml_not_config_toml() {
        let refused = apply("base = = =\n", &set(ThemeBase::Light)).unwrap_err();

        assert!(refused.starts_with("theme.toml has a syntax error"), "{refused}");
    }

    #[test]
    fn other_edits_still_name_config_toml() {
        let refused = apply("x = = =\n", &Edit::SetReconnect(true)).unwrap_err();

        assert!(refused.starts_with("config.toml has a syntax error"), "{refused}");
    }
}

#[test]
fn set_language_writes_the_code_under_general() {
    assert_eq!(apply("", &Edit::SetLanguage(Some("el".to_string()))).unwrap(), "[general]\nlanguage = \"el\"\n");
    assert_eq!(
        apply("[general]\nlanguage = \"el\"\n", &Edit::SetLanguage(Some("en".to_string()))).unwrap(),
        "[general]\nlanguage = \"en\"\n"
    );
}

#[test]
fn set_language_to_automatic_writes_auto_and_keeps_other_settings() {
    let written =
        apply("# mine\n[general]\nlanguage = \"el\"\n[edit]\nauto_upload = false\n", &Edit::SetLanguage(None)).unwrap();

    assert!(written.starts_with("# mine\n[general]\nlanguage = \"auto\"\n"), "{written}");
    assert!(written.contains("[edit]\nauto_upload = false\n"), "{written}");
}

#[test]
fn set_search_limits_write_whole_numbers_under_search() {
    assert_eq!(apply("", &Edit::SetSearchMaxDepth(8)).unwrap(), "[search]\nmax_depth = 8\n");
    assert_eq!(apply("", &Edit::SetSearchMaxResults(250)).unwrap(), "[search]\nmax_results = 250\n");
    assert_eq!(apply("[search]\nmax_depth = 8\n", &Edit::SetSearchMaxDepth(3)).unwrap(), "[search]\nmax_depth = 3\n");
}

#[test]
fn set_search_limits_keep_the_preview_setting_and_comments() {
    let start = "# mine\n[search]\npreview = true # keep\n";

    let written = apply(&apply(start, &Edit::SetSearchMaxDepth(5)).unwrap(), &Edit::SetSearchMaxResults(40)).unwrap();

    assert!(written.starts_with(start), "{written}");
    assert!(written.contains("max_depth = 5") && written.contains("max_results = 40"), "{written}");
}

#[test]
fn set_embedded_terminal_writes_the_flag_next_to_the_command() {
    let before = "[terminal]\ncommand = \"kitty\"\n";

    let written = apply(before, &Edit::SetEmbeddedTerminal(false)).unwrap();

    assert_eq!(written, "[terminal]\ncommand = \"kitty\"\nembedded = false\n");
    assert_eq!(
        apply(&written, &Edit::SetEmbeddedTerminal(true)).unwrap(),
        "[terminal]\ncommand = \"kitty\"\nembedded = true\n"
    );
}

#[test]
fn set_refresh_auto_creates_the_nested_table_and_keeps_comments() {
    let before = "# my notes\n[edit]\nauto_upload = false # keep\n";

    let written = apply(before, &Edit::SetRefreshAuto { tab: RefreshTab::Ports, auto: true }).unwrap();

    assert!(written.starts_with("# my notes\n[edit]\nauto_upload = false # keep\n"), "{written}");
    assert!(written.contains("[refresh.ports]\nauto = true\n"), "{written}");
    assert_eq!(
        apply("", &Edit::SetRefreshAuto { tab: RefreshTab::Health, auto: false }).unwrap(),
        "[refresh.health]\nauto = false\n"
    );
}

#[test]
fn set_refresh_interval_updates_one_tab_without_touching_the_others() {
    let before =
        "[refresh.health]\nauto = true\ninterval_seconds = 20 # keep\n\n[refresh.services]\ninterval_seconds = 30\n";

    let written = apply(before, &Edit::SetRefreshInterval { tab: RefreshTab::Services, seconds: 90 }).unwrap();

    assert!(written.contains("[refresh.health]\nauto = true\ninterval_seconds = 20 # keep\n"), "{written}");
    assert!(written.contains("[refresh.services]\ninterval_seconds = 90\n"), "{written}");
    assert_eq!(written.matches("interval_seconds").count(), 2);
    assert_eq!(
        apply("", &Edit::SetRefreshInterval { tab: RefreshTab::Ports, seconds: 300 }).unwrap(),
        "[refresh.ports]\ninterval_seconds = 300\n"
    );
}

#[test]
fn set_logs_max_lines_creates_the_table_and_keeps_comments_and_other_tables() {
    let before = "# my notes\n[edit]\nauto_upload = false # keep\n";

    let written = apply(before, &Edit::SetLogsMaxLines(50000)).unwrap();

    assert!(written.starts_with("# my notes\n[edit]\nauto_upload = false # keep\n"), "{written}");
    assert!(written.contains("[logs]\nmax_lines = 50000\n"), "{written}");
    assert_eq!(apply("", &Edit::SetLogsMaxLines(1000)).unwrap(), "[logs]\nmax_lines = 1000\n");
}

#[test]
fn set_logs_initial_lines_updates_only_its_own_key() {
    let before = "[logs]\nmax_lines = 30000 # keep\ninitial_lines = 100\n\n[search]\nmax_depth = 4\n";

    let written = apply(before, &Edit::SetLogsInitialLines(0)).unwrap();

    assert!(written.contains("[logs]\nmax_lines = 30000 # keep\ninitial_lines = 0\n"), "{written}");
    assert!(written.contains("[search]\nmax_depth = 4\n"), "{written}");
    assert_eq!(apply("", &Edit::SetLogsInitialLines(5000)).unwrap(), "[logs]\ninitial_lines = 5000\n");
}

#[test]
fn set_logs_max_lines_updates_only_its_own_key() {
    let before = "[logs]\nmax_lines = 30000\ninitial_lines = 100 # keep\n\n[search]\nmax_depth = 4\n";

    let written = apply(before, &Edit::SetLogsMaxLines(1000)).unwrap();

    assert!(written.contains("[logs]\nmax_lines = 1000\ninitial_lines = 100 # keep\n"), "{written}");
    assert!(written.contains("[search]\nmax_depth = 4\n"), "{written}");
}

#[test]
fn endpoints_are_written_replaced_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "# mine\n[agent]\nprovider = \"ollama\"\n").unwrap();
    let gateway = porthmos_provider::ProviderId::parse("compatible:gateway").unwrap();
    let set = |provider, address: &str, runs_here| {
        let address = address.to_string();
        save(&path, &Edit::SetEndpoint { provider, address, runs_here, context_window: 32_768 }).unwrap();
    };

    set(porthmos_provider::ProviderKind::Ollama.into(), "http://localhost:11500", true);
    set(gateway.clone(), "https://llm.example/v1", false);

    let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(table["providers"]["ollama"]["address"].as_str(), Some("http://localhost:11500"));
    assert_eq!(table["providers"]["ollama"]["runs_here"].as_bool(), Some(true));
    assert_eq!(table["providers"]["ollama"]["context_window"].as_integer(), Some(32_768));
    assert_eq!(table["providers"]["compatible"]["gateway"]["address"].as_str(), Some("https://llm.example/v1"));

    save(&path, &Edit::RemoveProvider(gateway)).unwrap();
    save(&path, &Edit::RemoveProvider(porthmos_provider::ProviderKind::Ollama.into())).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("providers"), "{text}");
    assert!(text.contains("# mine") && text.contains("provider = \"ollama\""), "{text}");
}

#[test]
fn agent_policies_are_rewritten_whole_and_leave_the_other_agent_settings() {
    let before = "[agent]\nmodel = \"m\"\n\n[agent.policies.old]\nmode = \"ask\"\n";
    let rules = crate::CommandRules { allow: Vec::new(), deny: vec!["reboot".to_string()] };
    let policy = crate::AgentPolicy { mode: crate::AgentMode::Auto, rules };
    let policies = crate::AgentPolicies::from([("Web servers".to_string(), policy)]);

    let after = apply(before, &Edit::SetAgentPolicies(policies.clone())).unwrap();
    let (settings, warnings) = crate::config::settings::settings_from_file(toml::from_str(&after).unwrap());

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((settings.agent.model.as_str(), &settings.agent.policies), ("m", &policies));
    let cleared = apply(&after, &Edit::SetAgentPolicies(Default::default())).unwrap();
    assert!(!cleared.contains("policies") && cleared.contains("model"), "{cleared}");
}

#[test]
fn never_send_paths_round_trip_and_leave_other_settings() {
    let before = "[redaction]\nnever_send_paths = [\"old\"]\n\n[panel]\nshow_hidden = true\n";
    let redaction = crate::RedactionSettings {
        never_send_paths: vec!["*.vault".to_string()],
        hosts: [("my box".to_string(), vec!["/srv/**".to_string()])].into(),
    };

    let after = apply(before, &Edit::SetRedaction(redaction.clone())).unwrap();
    let (settings, warnings) = crate::config::settings::settings_from_file(toml::from_str(&after).unwrap());

    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(settings.redaction, redaction);
    let cleared = apply(&after, &Edit::SetRedaction(Default::default())).unwrap();
    assert!(!cleared.contains("never_send") && cleared.contains("show_hidden"), "{cleared}");
}

#[test]
fn a_gui_text_is_written_trimmed_and_blank_removes_it() {
    let text = |value: &str| Edit::SetGuiText { key: "date_format", value: Some(value.to_string()) };

    let written = apply("", &text("  relative ")).unwrap();
    assert_eq!(written, "[gui]\ndate_format = \"relative\"\n");

    assert_eq!(apply(&written, &text("  ")).unwrap(), "");
    let kept =
        apply("[gui]\ntext_size = 14\ndate_format = \"iso\"\n", &Edit::SetGuiText { key: "date_format", value: None });
    assert_eq!(kept.unwrap(), "[gui]\ntext_size = 14\n");
}

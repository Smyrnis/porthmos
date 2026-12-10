use super::*;
use crate::profiles::Labels;

#[test]
fn config_path_is_connections_toml_under_config_dir() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(paths.config_dir.join("connections.toml"), "[connections.web]\nhost = \"h\"\nusername = \"u\"\n")
        .unwrap();

    let names: Vec<String> = load(&paths).unwrap().into_iter().map(|profile| profile.name).collect();

    assert_eq!(names, vec!["web".to_string()]);
}

#[test]
fn load_from_a_missing_file_returns_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");

    let profiles = load_from(&path).unwrap();

    assert!(profiles.is_empty());
}

#[test]
fn load_from_parses_connection_tables_and_fills_in_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        r#"
[connections.production]
host = "server.example.com"
port = 2222
username = "deploy"
identity_file = "/home/user/.ssh/id_ed25519"
remote_path = "/var/www/app"
"#,
    )
    .unwrap();

    let profiles = load_from(&path).unwrap();

    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "production");
    assert_eq!(profiles[0].host, "server.example.com");
    assert_eq!(profiles[0].port, Some(2222));
    assert_eq!(profiles[0].username, "deploy");
    assert_eq!(profiles[0].options.get("identity_file").map(String::as_str), Some("/home/user/.ssh/id_ed25519"));
}

#[test]
fn load_from_defaults_port_to_22_when_omitted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        r#"
[connections.staging]
host = "staging.example.com"
username = "deploy"
"#,
    )
    .unwrap();

    let profiles = load_from(&path).unwrap();

    assert_eq!(profiles[0].port, None);
    assert_eq!(crate::profiles::ConnectionEntry::from_profile(profiles[0].clone(), 22).port, 22);
}

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[test]
fn save_to_creates_a_new_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let profile = ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: "prod".to_string(),
        host: "server.example.com".to_string(),
        protocol: "sftp".to_string(),
        port: Some(22),
        username: "deploy".to_string(),
        options: std::collections::BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    };

    save_to(&path, &profile).unwrap();
    let loaded = load_from(&path).unwrap();

    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0], profile);
}

#[test]
fn save_to_overwrites_an_existing_entry_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut profile = ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: "prod".to_string(),
        host: "old-host.example.com".to_string(),
        protocol: "sftp".to_string(),
        port: Some(22),
        username: "deploy".to_string(),
        options: std::collections::BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    };
    save_to(&path, &profile).unwrap();

    profile.host = "new-host.example.com".to_string();
    save_to(&path, &profile).unwrap();

    let loaded = load_from(&path).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].host, "new-host.example.com");
}

#[test]
fn delete_from_removes_one_entry_and_leaves_others() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    save_to(
        &path,
        &ConnectionProfile {
            environment: None,
            local_model_only: false,
            name: "prod".to_string(),
            host: "a.example.com".to_string(),
            protocol: "sftp".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: std::collections::BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();
    save_to(
        &path,
        &ConnectionProfile {
            environment: None,
            local_model_only: false,
            name: "staging".to_string(),
            host: "b.example.com".to_string(),
            protocol: "sftp".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: std::collections::BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();

    delete_from(&path, "prod").unwrap();

    let loaded = load_from(&path).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "staging");
}

#[cfg(unix)]
#[test]
fn save_to_sets_file_permissions_to_owner_read_write_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    save_to(
        &path,
        &ConnectionProfile {
            environment: None,
            local_model_only: false,
            name: "prod".to_string(),
            host: "a.example.com".to_string(),
            protocol: "sftp".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: std::collections::BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();

    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[cfg(unix)]
#[test]
fn save_to_leaves_the_original_file_untouched_if_the_write_fails() {
    if !porthmos_vfs::testing::read_only_folders_block_writes() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let original = ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: "prod".to_string(),
        host: "a.example.com".to_string(),
        protocol: "sftp".to_string(),
        port: Some(22),
        username: "deploy".to_string(),
        options: std::collections::BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    };
    save_to(&path, &original).unwrap();

    let mut perms = fs::metadata(dir.path()).unwrap().permissions();
    perms.set_mode(0o500);
    fs::set_permissions(dir.path(), perms.clone()).unwrap();

    let mut updated = original.clone();
    updated.host = "b.example.com".to_string();
    let result = save_to(&path, &updated);

    perms.set_mode(0o700);
    fs::set_permissions(dir.path(), perms).unwrap();

    assert!(result.is_err());
    let loaded = load_from(&path).unwrap();
    assert_eq!(loaded[0].host, "a.example.com");
}

#[test]
fn save_to_creates_the_parent_directory_if_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("config.toml");
    save_to(
        &path,
        &ConnectionProfile {
            environment: None,
            local_model_only: false,
            name: "prod".to_string(),
            host: "a.example.com".to_string(),
            protocol: "sftp".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: std::collections::BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();

    assert!(path.exists());
}

#[test]
fn an_existing_flat_profile_round_trips_without_new_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.toml");
    std::fs::write(
        &path,
        "[connections.web]\nhost = \"example.com\"\nport = 2222\nusername = \"deploy\"\nidentity_file = \"/home/u/.ssh/id_ed25519\"\nremote_path = \"/var/www\"\n",
    )
    .unwrap();
    let profiles = load_from(&path).unwrap();
    assert_eq!(profiles[0].protocol, "sftp");
    assert_eq!(profiles[0].options.get("remote_path").map(String::as_str), Some("/var/www"));

    let copy = dir.path().join("copy.toml");
    save_to(&copy, &profiles[0]).unwrap();
    let before: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
    let after: toml::Table = std::fs::read_to_string(&copy).unwrap().parse().unwrap();
    assert_eq!(before, after);
}

fn labels(group: &str, tags: &[&str]) -> Labels {
    Labels {
        environment: None,
        local_model_only: false,
        group: Some(group.to_string()),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    }
}

fn sample_profile(name: &str) -> ConnectionProfile {
    ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: name.to_string(),
        protocol: "sftp".to_string(),
        host: "h".to_string(),
        port: None,
        username: "u".to_string(),
        group: None,
        tags: Vec::new(),
        options: std::collections::BTreeMap::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    }
}

#[test]
fn ssh_labels_are_saved_loaded_and_kept_next_to_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(paths.connections_file(), "[connections.web]\nhost = \"h\"\nusername = \"u\"\n").unwrap();

    save_ssh_labels(&paths, "web1", &labels("Work", &["prod"])).unwrap();

    assert_eq!(load_ssh_labels(&paths).unwrap().get("web1"), Some(&labels("Work", &["prod"])));
    assert_eq!(load(&paths).unwrap().len(), 1);
    let text = std::fs::read_to_string(paths.connections_file()).unwrap();
    assert!(text.contains("[ssh_hosts.web1]"), "{text}");
}

#[test]
fn saving_empty_labels_removes_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &labels("Work", &[])).unwrap();

    save_ssh_labels(&paths, "web1", &Labels::default()).unwrap();

    assert!(load_ssh_labels(&paths).unwrap().is_empty());
    let text = std::fs::read_to_string(paths.connections_file()).unwrap();
    assert!(!text.contains("ssh_hosts"), "{text}");
}

#[test]
fn moving_labels_replaces_any_record_at_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "old", &labels("A", &["x"])).unwrap();
    save_ssh_labels(&paths, "new", &labels("B", &[])).unwrap();

    move_ssh_labels(&paths, "old", "new").unwrap();

    let all = load_ssh_labels(&paths).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all.get("new"), Some(&labels("A", &["x"])));
}

#[test]
fn forgetting_labels_removes_only_that_record() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "a", &labels("A", &[])).unwrap();
    save_ssh_labels(&paths, "b", &labels("B", &[])).unwrap();

    forget_ssh_labels(&paths, "a").unwrap();

    assert_eq!(load_ssh_labels(&paths).unwrap().keys().collect::<Vec<_>>(), vec!["b"]);
}

#[test]
fn saving_a_profile_keeps_ssh_labels() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &labels("Work", &[])).unwrap();

    save(&paths, &sample_profile("web")).unwrap();

    assert_eq!(load_ssh_labels(&paths).unwrap().len(), 1);
}

#[test]
fn a_profile_with_group_and_tags_round_trips_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mut profile = sample_profile("web");
    profile.group = Some("Work/Web".into());
    profile.tags = vec!["prod".into(), "db".into()];

    save(&paths, &profile).unwrap();

    assert_eq!(load(&paths).unwrap(), vec![profile]);
}

#[test]
fn profile_markers_are_rewritten_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save(&paths, &sample_profile("web")).unwrap();
    save(&paths, &sample_profile("other")).unwrap();

    assert!(set_profile_markers(&paths, "web", &["password".to_string()]).unwrap());
    let profiles = load(&paths).unwrap();
    let web = profiles.iter().find(|profile| profile.name == "web").unwrap();
    let other = profiles.iter().find(|profile| profile.name == "other").unwrap();
    assert_eq!(web.in_keyring, vec!["password"]);
    assert!(other.in_keyring.is_empty());
    assert!(!set_profile_markers(&paths, "gone", &["password".to_string()]).unwrap());
    assert_eq!(load(&paths).unwrap().len(), 2);
}

#[test]
fn ssh_markers_create_and_clear_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());

    set_ssh_markers(&paths, "web1", &["password".to_string()]).unwrap();
    assert_eq!(load_ssh_labels(&paths).unwrap()["web1"].in_keyring, vec!["password"]);
    set_ssh_markers(&paths, "web1", &[]).unwrap();
    assert!(load_ssh_labels(&paths).unwrap().is_empty());
}

#[test]
fn ssh_markers_keep_the_group_and_tags() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &labels("Work", &["prod"])).unwrap();

    set_ssh_markers(&paths, "web1", &["password".to_string()]).unwrap();
    set_ssh_markers(&paths, "web1", &[]).unwrap();

    let record = &load_ssh_labels(&paths).unwrap()["web1"];
    assert_eq!(record.group.as_deref(), Some("Work"));
    assert_eq!(record.tags, vec!["prod"]);
    assert!(record.in_keyring.is_empty());
}

#[test]
fn saving_labels_keeps_a_marker_and_ignores_one_from_the_caller() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    set_ssh_markers(&paths, "web1", &["password".to_string()]).unwrap();

    save_ssh_labels(&paths, "web1", &Labels::default()).unwrap();
    assert_eq!(load_ssh_labels(&paths).unwrap()["web1"].in_keyring, vec!["password"]);

    let spoofed = Labels {
        environment: None,
        local_model_only: false,
        group: None,
        tags: Vec::new(),
        in_keyring: vec!["password".into()],
        color: None,
        policy: Default::default(),
    };
    save_ssh_labels(&paths, "web2", &spoofed).unwrap();
    assert!(!load_ssh_labels(&paths).unwrap().contains_key("web2"));
}

#[test]
fn an_old_plaintext_password_never_survives_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(
        paths.connections_file(),
        "[connections.web]\nhost = \"h\"\nusername = \"u\"\npassword = \"hunter2\"\n",
    )
    .unwrap();

    save(&paths, &sample_profile("other")).unwrap();

    let text = std::fs::read_to_string(paths.connections_file()).unwrap();
    assert!(!text.contains("hunter2") && !text.contains("password"), "{text}");
    assert_eq!(load(&paths).unwrap().len(), 2);
}

#[test]
fn a_malformed_connections_file_reports_the_line_but_not_its_contents() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(
        paths.connections_file(),
        "[connections.s3]\nhost = \"h\"\nusername = \"u\"\nsecret_access_key = \"AKIAEXAMPLE\n",
    )
    .unwrap();

    let error = format!("{:#}", load(&paths).unwrap_err());

    assert!(error.contains("line 4"), "{error}");
    assert!(!error.contains("AKIAEXAMPLE"), "{error}");
}

#[test]
fn a_malformed_connections_file_error_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(paths.connections_file(), "[connections.s3]\nhost = \"h\nusername = \"u\"\n").unwrap();

    let error = format!("{:#}", load(&paths).unwrap_err());

    assert!(error.contains("connections.toml"), "{error}");
    assert!(error.contains("line 2"), "{error}");
}

#[test]
fn save_many_to_adds_every_profile_and_keeps_the_existing_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let make = |name: &str| ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: name.to_string(),
        host: format!("{name}.example"),
        protocol: "sftp".to_string(),
        port: Some(22),
        username: "deploy".to_string(),
        options: std::collections::BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    };
    save_to(&path, &make("old")).unwrap();

    save_many_to(&path, &[make("a"), make("b"), make("c")]).unwrap();

    let names: Vec<String> = load_from(&path).unwrap().into_iter().map(|profile| profile.name).collect();
    assert_eq!(names, ["a", "b", "c", "old"]);
}

#[test]
fn save_many_to_leaves_the_original_file_untouched_if_the_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "[connections.old]\nhost = \"h\"\nusername = \"u\"\n").unwrap();
    fs::create_dir_all(path.with_extension("toml.tmp")).unwrap();
    let profile = ConnectionProfile {
        environment: None,
        local_model_only: false,
        name: "new".to_string(),
        host: "h".to_string(),
        protocol: "sftp".to_string(),
        port: None,
        username: "u".to_string(),
        options: std::collections::BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    };

    assert!(save_many_to(&path, &[profile]).is_err());

    let names: Vec<String> = load_from(&path).unwrap().into_iter().map(|profile| profile.name).collect();
    assert_eq!(names, ["old"]);
}

#[test]
fn an_environment_round_trips_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mut profile = sample_profile("web");
    profile.environment = Some("prod".into());

    save(&paths, &profile).unwrap();

    assert_eq!(load(&paths).unwrap(), vec![profile]);
    assert!(std::fs::read_to_string(paths.connections_file()).unwrap().contains("environment = \"prod\""));
}

#[test]
fn a_profile_without_an_environment_writes_no_environment_line() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());

    save(&paths, &sample_profile("web")).unwrap();

    assert!(!std::fs::read_to_string(paths.connections_file()).unwrap().contains("environment"));
}

#[test]
fn a_hand_edited_environment_survives_unrelated_saves_byte_for_byte() {
    let (_dir, paths) = paths_in(
        "[connections.web]\nhost = \"h\"\nusername = \"u\"\nenvironment = \"Prod \"\n[connections.other]\nhost = \"o\"\nusername = \"u\"\n",
    );

    set_profile_markers(&paths, "web", &["password".to_string()]).unwrap();
    let mut other = load(&paths).unwrap().into_iter().find(|profile| profile.name == "other").unwrap();
    other.host = "changed".into();
    save(&paths, &other).unwrap();

    let web = load(&paths).unwrap().into_iter().find(|profile| profile.name == "web").unwrap();
    assert_eq!(web.environment.as_deref(), Some("Prod "));
    assert!(std::fs::read_to_string(paths.connections_file()).unwrap().contains("environment = \"Prod \""));
}

#[test]
fn an_unknown_environment_loads_without_error_and_is_kept() {
    let (_dir, paths) = paths_in("[connections.web]\nhost = \"h\"\nusername = \"u\"\nenvironment = \"weird\"\n");

    let profiles = load(&paths).unwrap();
    assert_eq!(profiles[0].environment.as_deref(), Some("weird"));

    save(&paths, &profiles[0]).unwrap();
    assert!(std::fs::read_to_string(paths.connections_file()).unwrap().contains("environment = \"weird\""));
}

#[test]
fn a_number_where_the_environment_goes_loads_as_not_set_without_an_error() {
    let (_dir, paths) = paths_in(
        "[connections.web]\nhost = \"h\"\nusername = \"u\"\nenvironment = 5\n[ssh_hosts.web1]\nenvironment = true\ngroup = \"Work\"\n",
    );

    assert_eq!(load(&paths).unwrap()[0].environment, None);
    let labels = load_ssh_labels(&paths).unwrap();
    assert_eq!(labels["web1"].environment, None);
    assert_eq!(labels["web1"].group.as_deref(), Some("Work"));
}

fn paths_in(contents: &str) -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(paths.connections_file(), contents).unwrap();
    (dir, paths)
}

#[test]
fn ssh_labels_with_an_environment_are_written_under_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let record = Labels { environment: Some("prod".into()), ..Labels::default() };

    save_ssh_labels(&paths, "web1", &record).unwrap();

    let text = std::fs::read_to_string(paths.connections_file()).unwrap();
    assert!(text.contains("[ssh_hosts.web1]"));
    assert!(text.contains("environment = \"prod\""));
    assert_eq!(load_ssh_labels(&paths).unwrap()["web1"].environment.as_deref(), Some("prod"));
}

#[test]
fn a_labels_record_with_only_an_environment_is_not_empty() {
    assert!(!Labels { environment: Some("dev".into()), ..Labels::default() }.is_empty());
    assert!(Labels::default().is_empty());
}

#[test]
fn clearing_every_label_including_the_environment_removes_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &Labels { environment: Some("prod".into()), ..Labels::default() }).unwrap();

    save_ssh_labels(&paths, "web1", &Labels::default()).unwrap();

    assert!(load_ssh_labels(&paths).unwrap().is_empty());
}

#[test]
fn moving_labels_carries_the_environment() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "old", &Labels { environment: Some("staging".into()), ..Labels::default() }).unwrap();

    move_ssh_labels(&paths, "old", "new").unwrap();

    assert_eq!(load_ssh_labels(&paths).unwrap()["new"].environment.as_deref(), Some("staging"));
}

#[test]
fn setting_markers_keeps_the_environment_of_an_ssh_host() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &Labels { environment: Some("prod".into()), ..Labels::default() }).unwrap();

    set_ssh_markers(&paths, "web1", &["password".to_string()]).unwrap();

    assert_eq!(load_ssh_labels(&paths).unwrap()["web1"].environment.as_deref(), Some("prod"));
}

#[test]
fn local_model_only_round_trips_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mut profile = sample_profile("web");
    profile.local_model_only = true;

    save(&paths, &profile).unwrap();

    assert_eq!(load(&paths).unwrap(), vec![profile]);
    assert!(std::fs::read_to_string(paths.connections_file()).unwrap().contains("local_model_only = true"));
}

#[test]
fn a_profile_without_the_flag_writes_no_local_model_only_line() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());

    save(&paths, &sample_profile("web")).unwrap();

    assert!(!std::fs::read_to_string(paths.connections_file()).unwrap().contains("local_model_only"));
}

#[test]
fn a_non_bool_flag_loads_as_true_for_profiles_and_ssh_labels_without_an_error() {
    let (_dir, paths) = paths_in(
        "[connections.web]\nhost = \"h\"\nusername = \"u\"\nlocal_model_only = \"false\"\n[ssh_hosts.web1]\nlocal_model_only = 0\ngroup = \"Work\"\n",
    );

    assert!(load(&paths).unwrap()[0].local_model_only);
    let labels = load_ssh_labels(&paths).unwrap();
    assert!(labels["web1"].local_model_only);
    assert_eq!(labels["web1"].group.as_deref(), Some("Work"));
}

#[test]
fn ssh_labels_with_the_flag_are_written_under_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());

    save_ssh_labels(&paths, "web1", &Labels { local_model_only: true, ..Labels::default() }).unwrap();

    let text = std::fs::read_to_string(paths.connections_file()).unwrap();
    assert!(text.contains("[ssh_hosts.web1]"));
    assert!(text.contains("local_model_only = true"));
    assert!(load_ssh_labels(&paths).unwrap()["web1"].local_model_only);
}

#[test]
fn clearing_every_label_including_the_flag_removes_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &Labels { local_model_only: true, ..Labels::default() }).unwrap();

    save_ssh_labels(&paths, "web1", &Labels::default()).unwrap();

    assert!(load_ssh_labels(&paths).unwrap().is_empty());
}

#[test]
fn moving_labels_carries_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "old", &Labels { local_model_only: true, ..Labels::default() }).unwrap();

    move_ssh_labels(&paths, "old", "new").unwrap();

    assert!(load_ssh_labels(&paths).unwrap()["new"].local_model_only);
}

#[test]
fn setting_markers_keeps_the_flag_of_an_ssh_host() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    save_ssh_labels(&paths, "web1", &Labels { local_model_only: true, ..Labels::default() }).unwrap();

    set_ssh_markers(&paths, "web1", &["password".to_string()]).unwrap();

    assert!(load_ssh_labels(&paths).unwrap()["web1"].local_model_only);
}

#[test]
fn setting_profile_markers_keeps_the_flag() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mut profile = sample_profile("web");
    profile.local_model_only = true;
    save(&paths, &profile).unwrap();

    set_profile_markers(&paths, "web", &["password".to_string()]).unwrap();

    assert!(load(&paths).unwrap()[0].local_model_only);
}

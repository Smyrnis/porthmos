use std::collections::BTreeMap;

use porthmos_vfs::{Choice, CommonField, ConnectionForm, OptionField, OptionKind};

use super::*;
use crate::profiles::ConnectionSource;

const SECURITY: &[Choice] =
    &[Choice { value: "none", label: "None" }, Choice { value: "explicit", label: "Explicit TLS" }];

fn form() -> ConnectionForm {
    let mut form = ConnectionForm::standard(21);
    form.username = CommonField { label: "Access key ID", required: true };
    form.options = vec![
        OptionField { key: "bucket", label: "Bucket", required: true, kind: OptionKind::Text { default: "" } },
        OptionField { key: "region", label: "Region", required: false, kind: OptionKind::Text { default: "" } },
        OptionField { key: "token", label: "Session token", required: false, kind: OptionKind::Secret },
        OptionField {
            key: "security",
            label: "Security",
            required: false,
            kind: OptionKind::Choice { choices: SECURITY, default: "none" },
        },
        OptionField {
            key: "path_style",
            label: "Path-style",
            required: false,
            kind: OptionKind::Toggle { default: false },
        },
    ];
    form
}

fn draft(port: &str) -> ProfileDraft {
    ProfileDraft {
        environment: String::new(),
        local_model_only: false,
        protocol: "ftp".to_string(),
        name: " prod ".to_string(),
        host: " server.example.com ".to_string(),
        port: port.to_string(),
        username: " deploy ".to_string(),
        password: SecretEdit::Keep,
        remote_path: String::new(),
        options: BTreeMap::from([
            ("bucket".to_string(), " media ".to_string()),
            ("security".to_string(), "explicit".to_string()),
            ("path_style".to_string(), "true".to_string()),
        ]),
        group: String::new(),
        tags: String::new(),
        secret_options: Default::default(),
        color: String::new(),
        policy: Default::default(),
    }
}

fn entry(protocol: &str, options: &[(&str, &str)]) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        name: "prod".to_string(),
        protocol: protocol.to_string(),
        host: "old".to_string(),
        port: 21,
        username: "u".to_string(),
        password: None,
        options: options.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
        source: ConnectionSource::Profile,
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        color: None,
        policy: Default::default(),
    }
}

#[test]
fn a_valid_draft_is_trimmed_into_a_profile_of_its_protocol() {
    let profile = draft("2222").validate(&form(), None).unwrap();

    assert_eq!(
        (profile.name.as_str(), profile.host.as_str(), profile.port, profile.username.as_str()),
        ("prod", "server.example.com", Some(2222), "deploy")
    );
    assert_eq!(profile.protocol, "ftp");
    assert!(profile.in_keyring.is_empty());
    assert_eq!(
        profile.options,
        BTreeMap::from([
            ("bucket".to_string(), "media".to_string()),
            ("path_style".to_string(), "true".to_string()),
            ("security".to_string(), "explicit".to_string()),
        ])
    );
}

#[test]
fn an_empty_port_takes_the_forms_default() {
    assert_eq!(draft(" ").validate(&form(), None).unwrap().port, Some(21));
}

#[test]
fn a_non_numeric_or_zero_port_is_rejected_by_its_label() {
    assert_eq!(draft("abc").validate(&form(), None).unwrap_err(), "Port must be a number from 1-65535");
    assert_eq!(draft("0").validate(&form(), None).unwrap_err(), "Port must be a number from 1-65535");
}

#[test]
fn empty_required_common_fields_are_rejected_by_their_label() {
    let mut empty = draft("21");
    empty.name = " ".to_string();
    assert_eq!(empty.validate(&form(), None).unwrap_err(), "Name can't be empty");
    empty.name = "n".to_string();
    empty.host = String::new();
    assert_eq!(empty.validate(&form(), None).unwrap_err(), "Host can't be empty");
    empty.host = "h".to_string();
    empty.username = String::new();
    assert_eq!(empty.validate(&form(), None).unwrap_err(), "Access key ID can't be empty");
}

#[test]
fn a_required_password_must_be_given() {
    let mut form = form();
    form.password.required = true;

    assert_eq!(draft("21").validate(&form, None).unwrap_err(), "Password can't be empty");
}

#[test]
fn a_required_option_must_be_given() {
    let mut missing = draft("21");
    missing.options.insert("bucket".to_string(), "  ".to_string());

    assert_eq!(missing.validate(&form(), None).unwrap_err(), "Bucket can't be empty");
}

#[test]
fn a_choice_outside_the_list_is_rejected_with_the_choice_labels() {
    let mut odd = draft("21");
    odd.options.insert("security".to_string(), "implicit".to_string());

    assert_eq!(odd.validate(&form(), None).unwrap_err(), "Security must be one of: None, Explicit TLS");
}

#[test]
fn a_toggle_must_be_true_or_false() {
    let mut odd = draft("21");
    odd.options.insert("path_style".to_string(), "yes".to_string());

    assert_eq!(odd.validate(&form(), None).unwrap_err(), "Path-style must be on or off");
}

#[test]
fn empty_optional_options_are_not_saved() {
    let mut sparse = draft("21");
    sparse.options.insert("region".to_string(), "   ".to_string());

    assert!(!sparse.validate(&form(), None).unwrap().options.contains_key("region"));
}

#[test]
fn replaced_secrets_stay_untrimmed_in_the_draft_and_out_of_the_profile() {
    let mut spaced = draft("21");
    spaced.password = SecretEdit::Replace(" pw ".into());
    spaced.secret_options.insert("token".to_string(), SecretEdit::Replace(" tok ".into()));

    let profile = spaced.validate(&form(), None).unwrap();

    assert_eq!(spaced.password, SecretEdit::Replace(" pw ".into()));
    assert_eq!(spaced.secret_options["token"], SecretEdit::Replace(" tok ".into()));
    assert!(!profile.options.contains_key("token"));
    assert!(profile.in_keyring.is_empty());
}

#[test]
fn the_remote_folder_is_saved_trimmed_and_dropped_when_empty() {
    let mut with_folder = draft("21");
    with_folder.remote_path = " /var/www ".to_string();
    let saved = with_folder.validate(&form(), None).unwrap();
    assert_eq!(saved.options.get("remote_path").map(String::as_str), Some("/var/www"));

    with_folder.remote_path = "  ".to_string();
    assert!(!with_folder.validate(&form(), None).unwrap().options.contains_key("remote_path"));
}

#[test]
fn editing_with_the_same_protocol_keeps_options_the_form_does_not_describe() {
    let original = entry("ftp", &[("identity_file", "/k"), ("foo", "bar"), ("bucket", "old")]);

    let profile = draft("21").validate(&form(), Some(&original)).unwrap();

    assert_eq!(profile.options.get("foo").map(String::as_str), Some("bar"));
    assert_eq!(profile.options.get("identity_file").map(String::as_str), Some("/k"));
    assert_eq!(profile.options.get("bucket").map(String::as_str), Some("media"));
}

#[test]
fn a_cleared_remote_folder_is_not_brought_back_from_the_saved_profile() {
    let original = entry("ftp", &[("remote_path", "/old")]);

    assert!(!draft("21").validate(&form(), Some(&original)).unwrap().options.contains_key("remote_path"));
}

#[test]
fn switching_protocol_drops_the_old_protocols_options() {
    let original = entry("sftp", &[("identity_file", "/k"), ("foo", "bar")]);

    let profile = draft("21").validate(&form(), Some(&original)).unwrap();

    assert!(!profile.options.contains_key("identity_file"));
    assert!(!profile.options.contains_key("foo"));
}

#[test]
fn debug_never_prints_option_values_or_the_password() {
    let mut secret = draft("21");
    secret.password = SecretEdit::Replace("hunter2".into());
    secret.options.insert("token".to_string(), "s3cr3t".to_string());

    let printed = format!("{secret:?}");

    assert!(!printed.contains("hunter2"));
    assert!(!printed.contains("s3cr3t"));
    assert!(printed.contains("token"));
}

#[test]
fn a_required_secret_of_only_spaces_counts_as_empty() {
    let mut form = form();
    form.options.push(OptionField { key: "key", label: "Secret key", required: true, kind: OptionKind::Secret });
    let mut blank = draft("21");
    blank.options.insert("key".to_string(), "   ".to_string());

    assert_eq!(blank.validate(&form, None).unwrap_err(), "Secret key can't be empty");
}

#[test]
fn validate_normalizes_group_and_tags() {
    let form = ConnectionForm::standard(22);
    let draft = ProfileDraft {
        protocol: "sftp".into(),
        name: "web".into(),
        host: "h".into(),
        username: "u".into(),
        group: " Work / Web ".into(),
        tags: "prod, #db, Prod".into(),
        ..Default::default()
    };
    let profile = draft.validate(&form, None).unwrap();
    assert_eq!(profile.group.as_deref(), Some("Work/Web"));
    assert_eq!(profile.tags, vec!["prod", "db"]);
}

fn sftp_draft(password: SecretEdit) -> ProfileDraft {
    ProfileDraft {
        protocol: "sftp".into(),
        name: "web".into(),
        host: "h".into(),
        username: "u".into(),
        password,
        ..Default::default()
    }
}

fn marked(markers: &[&str]) -> ConnectionEntry {
    let mut saved = entry("sftp", &[]);
    saved.in_keyring = markers.iter().map(|marker| marker.to_string()).collect();
    saved.saved_password = markers.contains(&"password");
    saved
}

#[test]
fn keep_carries_the_saved_markers_and_replace_or_clear_drop_them() {
    let form = ConnectionForm::standard(22);
    let saved = marked(&["password"]);

    let kept = sftp_draft(SecretEdit::Keep).validate(&form, Some(&saved)).unwrap();
    let cleared = sftp_draft(SecretEdit::Clear).validate(&form, Some(&saved)).unwrap();
    let replaced = sftp_draft(SecretEdit::Replace("pw".into())).validate(&form, Some(&saved)).unwrap();

    assert_eq!(kept.in_keyring, vec!["password"]);
    assert!(cleared.in_keyring.is_empty());
    assert!(replaced.in_keyring.is_empty());
}

#[test]
fn switching_protocol_drops_every_marker() {
    let mut saved = marked(&["password"]);
    saved.protocol = "ftp".into();

    let profile = sftp_draft(SecretEdit::Keep).validate(&ConnectionForm::standard(22), Some(&saved)).unwrap();

    assert!(profile.in_keyring.is_empty());
}

#[test]
fn a_required_password_is_satisfied_by_a_kept_saved_one_only() {
    let mut form = ConnectionForm::standard(22);
    form.password.required = true;

    assert!(sftp_draft(SecretEdit::Keep).validate(&form, Some(&marked(&["password"]))).is_ok());
    assert_eq!(sftp_draft(SecretEdit::Keep).validate(&form, None).unwrap_err(), "Password can't be empty");
    assert_eq!(
        sftp_draft(SecretEdit::Keep).validate(&form, Some(&marked(&[]))).unwrap_err(),
        "Password can't be empty"
    );
    assert_eq!(
        sftp_draft(SecretEdit::Clear).validate(&form, Some(&marked(&["password"]))).unwrap_err(),
        "Password can't be empty"
    );
    assert_eq!(
        sftp_draft(SecretEdit::Replace(String::new())).validate(&form, None).unwrap_err(),
        "Password can't be empty"
    );
    assert!(sftp_draft(SecretEdit::Replace(" ".into())).validate(&form, None).is_ok());
}

#[test]
fn secret_options_never_land_in_the_options_map_or_the_markers() {
    let draft = ProfileDraft {
        secret_options: BTreeMap::from([("token".to_string(), SecretEdit::Replace("t".into()))]),
        ..draft("21")
    };
    let profile = draft.validate(&form(), None).unwrap();
    assert!(!profile.options.contains_key("token"));
    assert!(profile.in_keyring.is_empty());
}

#[test]
fn a_kept_secret_option_keeps_its_marker() {
    let mut saved = entry("ftp", &[]);
    saved.in_keyring = vec!["token".into()];

    let profile = draft("21").validate(&form(), Some(&saved)).unwrap();

    assert_eq!(profile.in_keyring, vec!["token"]);
    assert!(!profile.options.contains_key("token"));
}

#[test]
fn a_required_secret_option_needs_a_value_or_a_kept_saved_one() {
    let mut form = form();
    form.options.push(OptionField { key: "key", label: "Secret key", required: true, kind: OptionKind::Secret });
    let mut saved = entry("ftp", &[]);
    saved.in_keyring = vec!["key".into()];

    assert_eq!(draft("21").validate(&form, None).unwrap_err(), "Secret key can't be empty");
    assert!(draft("21").validate(&form, Some(&saved)).is_ok());
    let mut blank = draft("21");
    blank.secret_options.insert("key".into(), SecretEdit::Replace("   ".into()));
    assert_eq!(blank.validate(&form, None).unwrap_err(), "Secret key can't be empty");
}

#[test]
fn an_old_plaintext_secret_option_is_not_carried_into_the_new_profile() {
    let saved = entry("ftp", &[("token", "old-plain")]);

    let profile = draft("21").validate(&form(), Some(&saved)).unwrap();

    assert!(!profile.options.contains_key("token"));
}

#[test]
fn debug_never_prints_a_replaced_secret() {
    assert!(!format!("{:?}", SecretEdit::Replace("hunter2".into())).contains("hunter2"));
    let mut secret = draft("21");
    secret.password = SecretEdit::Replace("hunter2".into());
    secret.secret_options.insert("token".into(), SecretEdit::Replace("s3cr3t".into()));
    let printed = format!("{secret:?}");
    assert!(!printed.contains("hunter2") && !printed.contains("s3cr3t"), "{printed}");
    assert!(printed.contains("Replace"), "{printed}");
}

fn problem_field(draft: &ProfileDraft, form: &ConnectionForm) -> &'static str {
    draft.validate(form, None).unwrap_err().field
}

#[test]
fn a_bad_port_points_at_the_port_field() {
    assert_eq!(problem_field(&draft("abc"), &form()), "port");
}

#[test]
fn an_empty_common_field_points_at_that_field() {
    let mut empty = draft("21");
    empty.name = " ".to_string();
    assert_eq!(problem_field(&empty, &form()), "name");
    empty.name = "n".to_string();
    empty.host = String::new();
    assert_eq!(problem_field(&empty, &form()), "host");
    empty.host = "h".to_string();
    empty.username = String::new();
    assert_eq!(problem_field(&empty, &form()), "username");
}

#[test]
fn a_missing_password_points_at_the_password_field() {
    let mut form = form();
    form.password.required = true;

    assert_eq!(problem_field(&draft("21"), &form), "password");
}

#[test]
fn a_bad_protocol_option_points_at_its_own_key() {
    let mut missing = draft("21");
    missing.options.insert("bucket".to_string(), String::new());
    assert_eq!(problem_field(&missing, &form()), "bucket");

    let mut odd = draft("21");
    odd.options.insert("security".to_string(), "implicit".to_string());
    assert_eq!(problem_field(&odd, &form()), "security");

    let mut toggle = draft("21");
    toggle.options.insert("path_style".to_string(), "yes".to_string());
    assert_eq!(problem_field(&toggle, &form()), "path_style");
}

#[test]
fn a_missing_secret_option_points_at_its_key() {
    let mut form = form();
    form.options[2].required = true;

    assert_eq!(problem_field(&draft("21"), &form), "token");
}

#[test]
fn the_first_problem_in_form_order_is_the_one_reported() {
    let mut both = draft("abc");
    both.host = String::new();

    assert_eq!(problem_field(&both, &form()), "host");
}

#[test]
fn an_environment_in_any_spelling_is_stored_as_its_canonical_word() {
    for (text, stored) in [("Production", "prod"), (" dev ", "dev"), ("STAGE", "staging"), ("prod", "prod")] {
        let mut new = draft("21");
        new.environment = text.to_string();
        assert_eq!(new.validate(&form(), None).unwrap().environment.as_deref(), Some(stored), "{text:?}");
    }
}

#[test]
fn an_empty_environment_means_not_set() {
    for text in ["", "   "] {
        let mut new = draft("21");
        new.environment = text.to_string();
        assert_eq!(new.validate(&form(), None).unwrap().environment, None);
    }
}

#[test]
fn an_unknown_environment_is_a_problem_on_its_own_field() {
    let mut new = draft("21");
    new.environment = "nonsense".to_string();
    let problem = new.validate(&form(), None).unwrap_err();
    assert_eq!(problem.field, "environment");
    assert_eq!(problem.message, crate::i18n::text("draft.environment"));
}

#[test]
fn the_draft_debug_output_names_the_environment() {
    let mut new = draft("21");
    new.environment = "prod".to_string();
    assert!(format!("{new:?}").contains("environment"));
}

fn saved_with_environment(text: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: Some(text.to_string()),
        local_model_only: false,
        name: "prod".to_string(),
        protocol: "ftp".to_string(),
        host: "server.example.com".to_string(),
        port: 21,
        username: "deploy".to_string(),
        password: None,
        options: BTreeMap::new(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

#[test]
fn an_unrecognised_environment_already_saved_is_kept_as_written() {
    let saved = saved_with_environment("qa-eu");
    let mut new = draft("21");
    new.environment = "qa-eu".to_string();

    let profile = new.validate(&form(), Some(&saved)).unwrap();

    assert_eq!(profile.environment.as_deref(), Some("qa-eu"));
}

#[test]
fn a_different_unrecognised_environment_is_still_refused() {
    let saved = saved_with_environment("qa-eu");
    let mut new = draft("21");
    new.environment = "qa-us".to_string();

    assert_eq!(new.validate(&form(), Some(&saved)).unwrap_err().field, "environment");
    assert_eq!(new.validate(&form(), None).unwrap_err().field, "environment");
}

fn saved_local_model_only() -> ConnectionEntry {
    ConnectionEntry { local_model_only: true, ..saved_with_environment("prod") }
}

#[test]
fn a_draft_sets_the_flag_on_the_profile() {
    let mut new = draft("21");
    assert!(!new.validate(&form(), None).unwrap().local_model_only);
    new.local_model_only = true;
    assert!(new.validate(&form(), None).unwrap().local_model_only);
}

#[test]
fn clearing_the_flag_in_a_draft_clears_it_on_the_profile() {
    let saved = saved_local_model_only();

    let profile = draft("21").validate(&form(), Some(&saved)).unwrap();

    assert!(!profile.local_model_only);
}

#[test]
fn a_draft_for_a_saved_connection_without_the_flag_stays_without_it() {
    let saved = saved_with_environment("prod");

    assert!(!draft("21").validate(&form(), Some(&saved)).unwrap().local_model_only);
}

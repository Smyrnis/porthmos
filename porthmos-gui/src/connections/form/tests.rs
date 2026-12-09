use std::collections::BTreeMap;

use porthmos_core::profiles::{ConnectionEntry, ConnectionSource, SecretEdit};
use porthmos_core::{Choice as CoreChoice, ConnectionForm, OptionField, OptionKind, ProtocolInfo};

use super::*;

const TYPED: &str = "hunter2-marker";

fn builtin() -> Vec<ProtocolInfo> {
    crate::testing::builtin_infos()
}

const MODES: &[CoreChoice] =
    &[CoreChoice { value: "fast", label: "Fast" }, CoreChoice { value: "safe", label: "Safe" }];

fn with_secret_option() -> Vec<ProtocolInfo> {
    let mut form = ConnectionForm::standard(99);
    form.options = vec![
        OptionField { key: "token", label: "Token", required: true, kind: OptionKind::Secret },
        OptionField {
            key: "mode",
            label: "Mode",
            required: false,
            kind: OptionKind::Choice { choices: MODES, default: "fast" },
        },
        OptionField { key: "tls", label: "Use TLS", required: false, kind: OptionKind::Toggle { default: true } },
        OptionField { key: "zone", label: "Zone", required: false, kind: OptionKind::Text { default: "eu" } },
    ];
    vec![ProtocolInfo { id: "custom", display_name: "Custom", description: "", limits_note: None, form }]
}

fn entry(protocol: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        name: "prod".to_string(),
        protocol: protocol.to_string(),
        host: "example.com".to_string(),
        port: 2200,
        username: "me".to_string(),
        password: None,
        options: BTreeMap::from([("remote_path".to_string(), "/srv".to_string())]),
        group: Some("Work".to_string()),
        tags: vec!["a".to_string(), "b".to_string()],
        saved_password: true,
        in_keyring: vec!["password".to_string()],
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

fn text_of(state: &FormState, key: &str) -> String {
    match state.fields().into_iter().find(|field| field.key == key).unwrap().kind {
        FieldKind::Text(value) => value,
        other => panic!("{key}: {other:?}"),
    }
}

fn fill_required(state: &mut FormState) {
    state.set_text("name", "n".to_string());
    for field in state.fields() {
        if !field.required {
            continue;
        }
        match field.kind {
            FieldKind::Text(value) if value.is_empty() => state.set_text(&field.key, "x".to_string()),
            FieldKind::Secret { .. } => state.set_secret(&field.key, "s".to_string()),
            _ => {}
        }
    }
}

fn info<'a>(infos: &'a [ProtocolInfo], id: &str) -> &'a ProtocolInfo {
    infos.iter().find(|info| info.id == id).unwrap()
}

#[test]
fn new_returns_none_without_protocols() {
    assert!(FormState::new(&[], None).is_none());
}

#[test]
fn add_form_starts_on_the_first_protocol_with_its_default_port() {
    let infos = builtin();
    let state = FormState::new(&infos, None).unwrap();

    assert_eq!(state.title(), "Add connection");
    assert_eq!(state.protocol(), infos[0].id);
    assert_eq!(text_of(&state, "port"), infos[0].form.port.default.to_string());
    assert!(state.original_name().is_none());
}

#[test]
fn every_builtin_protocol_builds_a_form_whose_filled_input_validates() {
    let infos = builtin();
    assert!(infos.len() >= 5);
    for protocol in &infos {
        let mut state = FormState::new(&infos, None).unwrap();
        state.set_protocol(protocol.id);
        fill_required(&mut state);

        let result = state.draft().validate(&protocol.form, None);

        assert!(result.is_ok(), "{}: {result:?}", protocol.id);
    }
}

#[test]
fn a_missing_required_field_is_rejected_by_validate() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");
    state.set_text("name", "n".to_string());
    state.set_text("username", "me".to_string());

    let error = state.draft().validate(&info(&infos, "sftp").form, None).unwrap_err();

    assert_eq!(error, "Host can't be empty");
}

#[test]
fn required_flags_follow_the_protocol_form() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");

    let required: Vec<String> =
        state.fields().into_iter().filter(|field| field.required).map(|field| field.key).collect();

    assert_eq!(required, ["name", "host", "username"]);
}

#[test]
fn changing_protocol_keeps_common_fields_and_resets_the_default_port() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");
    state.set_text("name", "n".to_string());
    state.set_text("host", "h".to_string());
    state.set_text("username", "me".to_string());

    state.set_protocol("ftp");

    assert_eq!(text_of(&state, "name"), "n");
    assert_eq!(text_of(&state, "host"), "h");
    assert_eq!(text_of(&state, "username"), "me");
    assert_eq!(text_of(&state, "port"), info(&infos, "ftp").form.port.default.to_string());
}

#[test]
fn changing_protocol_keeps_a_custom_port() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");
    state.set_text("port", "2222".to_string());

    state.set_protocol("ftp");

    assert_eq!(text_of(&state, "port"), "2222");
}

#[test]
fn edit_form_prefills_every_field_from_the_entry() {
    let infos = builtin();
    let state = FormState::new(&infos, Some(&entry("sftp"))).unwrap();

    assert_eq!(state.title(), "Edit connection");
    assert_eq!(state.original_name(), Some("prod"));
    assert_eq!(state.protocol(), "sftp");
    assert_eq!(text_of(&state, "name"), "prod");
    assert_eq!(text_of(&state, "group"), "Work");
    assert_eq!(text_of(&state, "tags"), "a, b");
    assert_eq!(text_of(&state, "host"), "example.com");
    assert_eq!(text_of(&state, "port"), "2200");
    assert_eq!(text_of(&state, "username"), "me");
    assert_eq!(text_of(&state, "remote_path"), "/srv");
}

#[test]
fn edit_form_marks_the_saved_password_and_keeps_it_by_default() {
    let infos = builtin();
    let state = FormState::new(&infos, Some(&entry("sftp"))).unwrap();

    let password = state.fields().into_iter().find(|field| field.key == "password").unwrap();

    assert!(matches!(password.kind, FieldKind::Secret { saved: true, forgotten: false, typed: false }));
    assert_eq!(state.draft().password, SecretEdit::Keep);
}

#[test]
fn typing_a_password_replaces_it_and_forgetting_clears_it() {
    let infos = builtin();
    let mut state = FormState::new(&infos, Some(&entry("sftp"))).unwrap();

    state.set_secret("password", TYPED.to_string());
    assert_eq!(state.draft().password, SecretEdit::Replace(TYPED.to_string()));

    state.forget_secret("password");
    assert_eq!(state.draft().password, SecretEdit::Clear);
    assert_eq!(state.secret_text("password"), "");

    state.undo_forget_secret("password");
    assert_eq!(state.draft().password, SecretEdit::Keep);
}

#[test]
fn a_password_left_empty_on_a_new_connection_is_clear() {
    let infos = builtin();
    let state = FormState::new(&infos, None).unwrap();

    assert_eq!(state.draft().password, SecretEdit::Clear);
}

#[test]
fn the_saved_password_does_not_follow_a_protocol_change() {
    let infos = builtin();
    let mut state = FormState::new(&infos, Some(&entry("sftp"))).unwrap();

    state.set_protocol("ftp");
    assert_eq!(state.draft().password, SecretEdit::Clear);
    let password = state.fields().into_iter().find(|field| field.key == "password").unwrap();
    assert!(matches!(password.kind, FieldKind::Secret { saved: false, .. }));

    state.set_protocol("sftp");
    assert_eq!(state.draft().password, SecretEdit::Keep);
}

#[test]
fn an_unavailable_protocol_is_listed_as_not_available() {
    let infos = builtin();
    let state = FormState::new(&infos, Some(&entry("gopher"))).unwrap();

    let choices = state.protocol_choices();

    assert_eq!(state.protocol(), "gopher");
    assert!(choices.iter().any(|choice| choice.value == "gopher" && choice.label == "gopher (not available)"));
    assert_eq!(choices.len(), infos.len() + 1);
    assert_eq!(text_of(&state, "host"), "example.com");
}

#[test]
fn option_fields_round_trip_into_the_draft() {
    let infos = with_secret_option();
    let mut state = FormState::new(&infos, None).unwrap();

    assert_eq!(text_of(&state, "zone"), "eu");
    state.set_text("zone", "us".to_string());
    state.set_choice("mode", "safe");
    state.set_toggle("tls", false);
    state.set_secret("token", TYPED.to_string());
    let draft = state.draft();

    assert_eq!(draft.options.get("zone").map(String::as_str), Some("us"));
    assert_eq!(draft.options.get("mode").map(String::as_str), Some("safe"));
    assert_eq!(draft.options.get("tls").map(String::as_str), Some("false"));
    assert_eq!(draft.secret_options.get("token"), Some(&SecretEdit::Replace(TYPED.to_string())));
}

#[test]
fn option_defaults_are_in_the_draft_before_anything_is_touched() {
    let infos = with_secret_option();
    let draft = FormState::new(&infos, None).unwrap().draft();

    assert_eq!(draft.options.get("mode").map(String::as_str), Some("fast"));
    assert_eq!(draft.options.get("tls").map(String::as_str), Some("true"));
    assert_eq!(draft.options.get("zone").map(String::as_str), Some("eu"));
}

#[test]
fn a_saved_secret_option_is_kept_unless_touched() {
    let infos = with_secret_option();
    let mut saved = entry("custom");
    saved.in_keyring = vec!["token".to_string()];
    saved.saved_password = false;
    let mut state = FormState::new(&infos, Some(&saved)).unwrap();

    assert_eq!(state.draft().secret_options.get("token"), Some(&SecretEdit::Keep));
    state.forget_secret("token");
    assert_eq!(state.draft().secret_options.get("token"), Some(&SecretEdit::Clear));
}

#[test]
fn debug_output_never_contains_a_typed_secret() {
    let infos = with_secret_option();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_secret("password", TYPED.to_string());
    state.set_secret("token", TYPED.to_string());

    assert!(!format!("{state:?}").contains(TYPED));
    assert!(!format!("{:?}", state.draft()).contains(TYPED));
    assert!(!format!("{:?}", state.fields()).contains(TYPED));
}

#[test]
fn editing_the_port_marks_it_as_custom() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");
    state.set_text("port", "22".to_string());
    state.set_text("port", "2022".to_string());

    state.set_protocol("ftp");

    assert_eq!(text_of(&state, "port"), "2022");
}

#[test]
fn check_reports_the_validation_message() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_protocol("sftp");
    assert_eq!(state.check(), Err("Name can't be empty".to_string()));

    fill_required(&mut state);

    assert_eq!(state.check(), Ok(()));
}

fn environment_selection(state: &FormState) -> Choice {
    match state.fields().into_iter().find(|field| field.key == "environment").unwrap().kind {
        FieldKind::Choice { selected, .. } => selected,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_form_offers_not_set_development_staging_and_production_after_the_tags() {
    let state = FormState::new(&builtin(), None).unwrap();
    let keys: Vec<String> = state.fields().into_iter().map(|field| field.key).collect();
    let tags = keys.iter().position(|key| key == "tags").unwrap();
    assert_eq!(keys[tags + 1], "environment");

    let field = state.fields().into_iter().find(|field| field.key == "environment").unwrap();
    let FieldKind::Choice { choices, selected } = field.kind else { panic!() };
    let values: Vec<&str> = choices.iter().map(|choice| choice.value.as_str()).collect();
    assert_eq!(values, ["", "dev", "staging", "prod"]);
    assert_eq!(selected.value, "");
}

#[test]
fn a_saved_environment_is_preselected_and_unknown_text_shows_as_not_set_but_is_kept() {
    let mut saved = entry("sftp");
    saved.environment = Some(" Production ".to_string());
    assert_eq!(environment_selection(&FormState::new(&builtin(), Some(&saved)).unwrap()).value, "prod");

    saved.environment = Some("qa".to_string());
    let state = FormState::new(&builtin(), Some(&saved)).unwrap();
    assert_eq!(environment_selection(&state).value, "");
    assert_eq!(state.draft().environment, "qa");
    assert!(state.check().is_ok());
}

#[test]
fn choosing_an_environment_reaches_the_draft_and_the_saved_profile() {
    let mut state = FormState::new(&builtin(), None).unwrap();
    fill_required(&mut state);
    state.set_choice("environment", "staging");

    assert_eq!(state.draft().environment, "staging");
    assert_eq!(environment_selection(&state).value, "staging");
    assert!(state.check().is_ok());
}

#[test]
fn picking_a_tier_or_not_set_replaces_an_unrecognised_saved_word() {
    let mut saved = entry("sftp");
    saved.environment = Some("qa".to_string());
    let mut state = FormState::new(&builtin(), Some(&saved)).unwrap();

    state.set_choice("environment", "");
    assert_eq!(state.draft().environment, "");

    state.set_choice("environment", "prod");
    assert_eq!(state.draft().environment, "prod");
}

fn flag_of(state: &FormState) -> bool {
    match state.fields().into_iter().find(|field| field.key == "local_model_only").unwrap().kind {
        FieldKind::Toggle(on) => on,
        other => panic!("local_model_only: {other:?}"),
    }
}

fn flagged() -> ConnectionEntry {
    ConnectionEntry { local_model_only: true, ..entry("sftp") }
}

#[test]
fn the_flag_sits_directly_after_the_environment() {
    let infos = builtin();
    let state = FormState::new(&infos, None).unwrap();
    let keys: Vec<String> = state.fields().into_iter().map(|field| field.key).collect();
    let environment = keys.iter().position(|key| key == "environment").unwrap();

    assert_eq!(keys[environment + 1], "local_model_only");
    assert!(!flag_of(&state));
    assert!(!state.draft().local_model_only);
}

#[test]
fn form_of_a_flagged_entry_starts_ticked_and_saving_untouched_keeps_it() {
    let infos = builtin();
    let state = FormState::new(&infos, Some(&flagged())).unwrap();

    assert!(flag_of(&state));
    assert!(state.draft().local_model_only);
    assert!(!state.draft().options.contains_key("local_model_only"));
}

#[test]
fn unticking_and_saving_sends_a_draft_without_the_flag() {
    let infos = builtin();
    let mut state = FormState::new(&infos, Some(&flagged())).unwrap();

    state.set_toggle("local_model_only", false);

    assert!(!state.draft().local_model_only);
}

#[test]
fn switching_protocol_in_the_form_keeps_the_ticked_flag() {
    let infos = builtin();
    let mut state = FormState::new(&infos, None).unwrap();
    state.set_toggle("local_model_only", true);

    state.set_protocol("ftp");

    assert!(flag_of(&state));
    assert!(state.draft().local_model_only);
}

#[test]
fn every_field_lands_in_a_section_and_a_required_one_is_never_folded_away() {
    use super::Section;

    assert_eq!(Section::of("host", true), Section::Server);
    assert_eq!(Section::of("bucket", true), Section::Server);
    assert_eq!(Section::of("password", false), Section::SignIn);
    assert_eq!(Section::of("identity_file", false), Section::SignIn);
    assert_eq!(Section::of("environment", false), Section::Organize);
    assert_eq!(Section::of("proxy_jump", false), Section::Advanced);
    assert_eq!(Section::of("proxy_jump", true), Section::Server);
}

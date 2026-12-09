use serde_json::json;

use super::*;

fn github_token() -> String {
    ["gh", "p_", &"q".repeat(36)].concat()
}

fn hostile_key() -> String {
    format!("evil\nkey {} {}", github_token(), "x".repeat(10_000))
}

#[test]
fn a_plain_identifier_is_kept_as_its_own_label() {
    assert_eq!(label("max_bytes"), "max_bytes");
    assert_eq!(label("read_file"), "read_file");
}

#[test]
fn anything_but_a_short_plain_identifier_becomes_the_hidden_marker() {
    for name in ["", "with space", "new\nline", "quote`", "dash-name", "ünicode", &"a".repeat(65), &hostile_key()] {
        assert_eq!(label(name), HIDDEN_LABEL, "{name:?}");
    }
    assert_eq!(label(&"a".repeat(64)), "a".repeat(64));
}

#[test]
fn a_secret_looking_identifier_becomes_the_hidden_marker() {
    assert_eq!(label(&github_token()), HIDDEN_LABEL);
}

#[test]
fn safe_error_hides_a_hostile_field_name_in_every_variant() {
    let key = hostile_key();
    for error in
        [ArgumentError::Unknown(key.clone()), ArgumentError::Missing(key.clone()), ArgumentError::Invalid(key.clone())]
    {
        let safe = safe_error(error);
        for shown in [safe.to_string(), format!("{safe:?}")] {
            assert!(!shown.contains("qqqqqqqq"), "{shown}");
            assert!(!shown.contains('\n'), "{shown}");
            assert!(shown.chars().count() < 100, "{shown}");
            assert!(shown.contains(HIDDEN_LABEL), "{shown}");
        }
    }
    assert_eq!(safe_error(ArgumentError::NotAnObject), ArgumentError::NotAnObject);
    assert_eq!(safe_error(ArgumentError::Invalid("path".into())), ArgumentError::Invalid("path".into()));
}

#[test]
fn summary_names_the_tool_and_fields_and_keeps_only_the_values_that_say_what_ran() {
    let token = github_token();
    let arguments = json!({ "path": format!("/srv/{token}"), "max_bytes": 12345, "content": "not recorded" });
    let text = summary("read_file", &arguments, None);
    assert!(text.starts_with("read_file "), "{text}");
    assert!(text.contains("path: /srv/"), "{text}");
    assert!(!text.contains(&token) && !text.contains("not recorded"), "{text}");
}

#[test]
fn summary_records_a_command_on_one_capped_line() {
    let text = summary("run_command", &json!({ "command": format!("ls\n  -la {}", "x".repeat(500)) }), None);
    assert!(text.contains("command: ls -la xxx"), "{text}");
    assert!(!text.contains('\n'));
    assert!(text.chars().count() < 260, "{text}");
}

#[test]
fn summary_of_non_object_arguments_is_the_tool_name() {
    assert_eq!(summary("get_server_info", &json!("ghp"), None), "get_server_info");
}

#[test]
fn summary_of_bad_arguments_names_the_field_and_never_the_value() {
    let arguments = json!({ "path": 7 });
    let problem = ArgumentError::Invalid("path".into());
    assert_eq!(summary("read_file", &arguments, Some(&problem)), "read_file path; invalid argument `path`");
}

#[test]
fn summary_with_hostile_keys_is_bounded_single_line_and_secret_free() {
    let mut fields = serde_json::Map::new();
    fields.insert(hostile_key(), json!(1));
    for index in 0..2000 {
        fields.insert(format!("field_{index}"), json!(index));
    }
    let text = summary(&hostile_key(), &Value::Object(fields), None);
    assert!(text.chars().count() <= MAX_SUMMARY_CHARS);
    assert!(!text.chars().any(char::is_control));
    assert!(!text.contains("qqqqqqqq"));
    assert!(text.starts_with(HIDDEN_LABEL));
}

#[test]
fn environment_names_follow_the_tier() {
    assert_eq!(environment(Some(Tier::Dev)), "dev");
    assert_eq!(environment(Some(Tier::Staging)), "staging");
    assert_eq!(environment(Some(Tier::Prod)), "prod");
    assert_eq!(environment(None), "");
}

#[test]
fn a_read_call_is_described_in_words_without_secrets() {
    let token = github_token();
    let text =
        readable("read_file", &json!({ "path": "/var/log/app.log", "max_bytes": 100, "x": format!("a {token}") }));
    assert!(text.starts_with("read file max bytes 100 path /var/log/app.log"), "{text}");
    assert!(!text.contains(&token));
    assert_eq!(readable("get_server_info", &json!({})), "get server info");
}

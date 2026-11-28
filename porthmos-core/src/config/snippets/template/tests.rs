use std::collections::BTreeMap;

use super::{MissingVariable, resolve, shell_quote, variables};

fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
}

#[test]
fn variables_lists_names_in_order_once() {
    assert_eq!(variables("a {{x}} b {{y}} {{x}}"), vec!["x", "y"]);
}

#[test]
fn variables_ignores_malformed_placeholders() {
    for text in ["{{ }}", "{{1a}}", "{{a b}}", "{{x", "{x}", "{{}}", "{{ x }}", "{{a-b}}", "x}}"] {
        assert!(variables(text).is_empty(), "{text}");
    }
}

#[test]
fn variables_accepts_underscore_and_digits_after_the_first_character() {
    assert_eq!(variables("{{_a1}} {{B_2}}"), vec!["_a1", "B_2"]);
}

#[test]
fn resolve_quotes_each_value() {
    assert_eq!(resolve("ls {{d}}", &values(&[("d", "a b")])).unwrap(), "ls 'a b'");
}

#[test]
fn resolve_neutralises_hostile_values() {
    let cases = [
        ("'; rm -rf ~; '", r"''\''; rm -rf ~; '\'''"),
        ("$(id)", "'$(id)'"),
        ("`id`", "'`id`'"),
        ("a\nb", "'a\nb'"),
        ("a;b|c&d", "'a;b|c&d'"),
        ("", "''"),
    ];
    for (value, quoted) in cases {
        assert_eq!(resolve("x {{v}}", &values(&[("v", value)])).unwrap(), format!("x {quoted}"));
        assert_eq!(shell_quote(value), quoted);
    }
}

#[test]
fn resolve_leaves_malformed_text_untouched() {
    let text = "echo {{ }} {{1a}} {{x {y}} }}";
    assert_eq!(resolve(text, &BTreeMap::new()).unwrap(), text);
}

#[test]
fn resolve_repeats_the_same_variable() {
    assert_eq!(resolve("{{a}} {{a}}", &values(&[("a", "1")])).unwrap(), "'1' '1'");
}

#[test]
fn resolve_reports_the_first_missing_variable() {
    assert_eq!(resolve("{{x}} {{y}} {{z}}", &values(&[("x", "1")])), Err(MissingVariable("y".to_string())));
}

#[test]
fn resolve_handles_adjacent_placeholders() {
    assert_eq!(resolve("{{a}}{{b}}", &values(&[("a", "1"), ("b", "2")])).unwrap(), "'1''2'");
}

#[test]
fn resolve_does_not_rescan_substituted_text() {
    assert_eq!(resolve("{{a}}", &values(&[("a", "{{b}}"), ("b", "no")])).unwrap(), "'{{b}}'");
}

#[test]
fn resolve_keeps_non_ascii_text_intact() {
    assert_eq!(resolve("ls {{d}} # ΟΔΟΣ", &values(&[("d", "οδός")])).unwrap(), "ls 'οδός' # ΟΔΟΣ");
}

#[test]
fn resolve_without_placeholders_returns_the_command_unchanged() {
    assert_eq!(resolve("df -h /var", &BTreeMap::new()).unwrap(), "df -h /var");
}

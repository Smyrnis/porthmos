use serde_json::json;

use super::*;

fn shown(error: &ArgumentError) -> String {
    format!("{error:?} {error}")
}

#[test]
fn rejects_non_object() {
    for value in [json!([]), json!("text"), json!(3), json!(null), json!(true)] {
        assert_eq!(Arguments::new(&value).err(), Some(ArgumentError::NotAnObject));
    }
}

#[test]
fn rejects_unknown_field_by_name() {
    let value = json!({"path": "/etc", "extra": 1});
    let arguments = Arguments::new(&value).unwrap();
    let error = arguments.reject_unknown(&["path"]).unwrap_err();
    assert_eq!(error, ArgumentError::Unknown("extra".into()));
    assert!(shown(&error).contains("extra"));
    assert!(arguments.reject_unknown(&["path", "extra"]).is_ok());
}

#[test]
fn missing_required_field_is_named() {
    let value = json!({});
    let error = Arguments::new(&value).unwrap().text("path", 10).unwrap_err();
    assert_eq!(error, ArgumentError::Missing("path".into()));
    assert!(shown(&error).contains("path"));
}

#[test]
fn wrong_type_is_named_and_value_not_echoed() {
    let secret = ["hunter", "2-token", "-value"].concat();
    let value = json!({"limit": secret, "path": 5});
    let arguments = Arguments::new(&value).unwrap();
    let number_error = arguments.number("limit", 0..=10).unwrap_err();
    assert_eq!(number_error, ArgumentError::Invalid("limit".into()));
    assert!(shown(&number_error).contains("limit"));
    assert!(!shown(&number_error).contains(&secret));
    let text_error = arguments.text("path", 10).unwrap_err();
    assert_eq!(text_error, ArgumentError::Invalid("path".into()));
}

#[test]
fn out_of_range_and_bad_text_values_are_not_echoed() {
    let secret = ["s3cr", "et-pass", "word"].concat();
    let nul = format!("{secret}\0");
    let long = secret.repeat(10);
    let value = json!({"nul": nul, "long": long, "big": 999_999});
    let arguments = Arguments::new(&value).unwrap();
    for error in [
        arguments.text("nul", 100).unwrap_err(),
        arguments.text("long", 5).unwrap_err(),
        arguments.number("big", 0..=10).unwrap_err(),
    ] {
        assert!(!shown(&error).contains(&secret));
        assert!(!shown(&error).contains("999999"));
    }
}

#[test]
fn text_rejects_nul_and_over_length() {
    let value = json!({"nul": "a\0b", "long": "abcdef", "empty": "", "ok": "abcde", "wide": "ééééé"});
    let arguments = Arguments::new(&value).unwrap();
    assert_eq!(arguments.text("nul", 10).unwrap_err(), ArgumentError::Invalid("nul".into()));
    assert_eq!(arguments.text("long", 5).unwrap_err(), ArgumentError::Invalid("long".into()));
    assert_eq!(arguments.text("empty", 5).unwrap_err(), ArgumentError::Invalid("empty".into()));
    assert_eq!(arguments.text("ok", 5).unwrap(), "abcde");
    assert_eq!(arguments.text("wide", 5).unwrap(), "ééééé");
}

#[test]
fn optional_text_is_none_when_absent_or_null() {
    let value = json!({"present": "x", "nothing": null});
    let arguments = Arguments::new(&value).unwrap();
    assert_eq!(arguments.optional_text("present", 5).unwrap(), Some("x"));
    assert_eq!(arguments.optional_text("nothing", 5).unwrap(), None);
    assert_eq!(arguments.optional_text("absent", 5).unwrap(), None);
    assert_eq!(arguments.optional_text("present", 0).unwrap_err(), ArgumentError::Invalid("present".into()));
}

#[test]
fn number_enforces_range() {
    let value = json!({"low": 0, "high": 10, "over": 11, "negative": -1, "fraction": 1.5});
    let arguments = Arguments::new(&value).unwrap();
    assert_eq!(arguments.number("low", 1..=10).unwrap_err(), ArgumentError::Invalid("low".into()));
    assert_eq!(arguments.number("high", 1..=10).unwrap(), Some(10));
    assert_eq!(arguments.number("over", 1..=10).unwrap_err(), ArgumentError::Invalid("over".into()));
    assert_eq!(arguments.number("negative", 0..=10).unwrap_err(), ArgumentError::Invalid("negative".into()));
    assert_eq!(arguments.number("fraction", 0..=10).unwrap_err(), ArgumentError::Invalid("fraction".into()));
    assert_eq!(arguments.number("absent", 0..=10).unwrap(), None);
}

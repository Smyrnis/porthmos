use super::*;

#[test]
fn quotes_plain_text() {
    assert_eq!(shell_quote("hello world"), "'hello world'");
}

#[test]
fn escapes_single_quotes() {
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
    assert_eq!(shell_quote("'"), "''\\'''");
}

#[test]
fn hostile_values_stay_one_quoted_word() {
    let long = "a".repeat(100_000);
    let hostile = ["; rm -rf /", "$(id)", "`id`", "line\nbreak", "-rf", "", "a'; id; '", long.as_str()];
    for value in hostile {
        let quoted = shell_quote(value);
        assert!(quoted.starts_with('\'') && quoted.ends_with('\''), "{value:?}");
        let inner = &quoted[1..quoted.len() - 1];
        let unescaped = inner.replace("'\\''", "");
        assert!(!unescaped.contains('\''), "{value:?}");
        assert_eq!(inner.replace("'\\''", "'"), value);
    }
}

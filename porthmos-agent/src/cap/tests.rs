use super::*;

const NOTE: &str = "\n[result cut here; narrow the request]";

#[test]
fn cap_result_keeps_a_short_text_and_its_flag() {
    assert_eq!(cap_result("short", false, 100), ("short".to_owned(), false));
    assert_eq!(cap_result("short", true, 100), ("short".to_owned(), true));
    assert_eq!(cap_result("exact", false, 5), ("exact".to_owned(), false));
}

#[test]
fn cap_result_cuts_on_a_char_boundary_and_notes_it() {
    let text = format!("ab{}", "é".repeat(40));
    let limit = NOTE.len() + 3;
    let (capped, truncated) = cap_result(&text, false, limit);
    assert!(truncated);
    assert_eq!(capped, format!("ab{NOTE}"));
    assert!(capped.len() <= limit);

    let limit = NOTE.len() + 4;
    let (capped, _) = cap_result(&text, false, limit);
    assert_eq!(capped, format!("abé{NOTE}"));

    let huge = "x".repeat(10 * 1024 * 1024);
    let limit = 48 * 1024;
    let (capped, truncated) = cap_result(&huge, false, limit);
    assert!(truncated);
    assert_eq!(capped.len(), limit);
    assert!(capped.ends_with(NOTE));

    let (capped, truncated) = cap_result(&huge, false, 10);
    assert!(truncated);
    assert_eq!(capped, NOTE[..10]);

    let (capped, truncated) = cap_result("ééééé", false, 0);
    assert!(truncated);
    assert_eq!(capped, "");
}

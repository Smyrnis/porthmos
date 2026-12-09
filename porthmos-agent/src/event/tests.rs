use super::*;

#[test]
fn released_text_debug_shows_size_only() {
    let outcome = ToolOutcome::Released { text: ReleasedText::new("password=hunter2"), truncated: false };
    let shown = format!(
        "{:?}",
        AgentEvent::ToolFinished { id: "a".into(), outcome, status: None, approval: None, reason: None }
    );

    assert!(!shown.contains("hunter2"));
    assert!(shown.contains("16 bytes"));
}

#[test]
fn released_text_keeps_what_it_was_given() {
    assert_eq!(ReleasedText::new("a\nb").as_str(), "a\nb");
    assert_eq!(ReleasedText::default().as_str(), "");
}

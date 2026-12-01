use super::*;

#[test]
fn tool_error_display_carries_only_the_reason() {
    assert_eq!(ToolError::Withheld.to_string(), "the output was withheld");
    assert_eq!(ToolError::Failed("timed out".into()).to_string(), "the tool failed: timed out");
}

#[test]
fn tool_output_defaults_are_empty() {
    let output = ToolOutput::default();
    assert!(output.text.is_empty() && output.stderr.is_empty());
    assert!(!output.truncated);
    assert_eq!(output.status, None);
}

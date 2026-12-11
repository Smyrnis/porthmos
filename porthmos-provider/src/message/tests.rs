use super::*;

#[test]
fn user_text_is_one_user_text_block() {
    assert_eq!(
        Message::user_text("hello there"),
        Message { role: Role::User, content: vec![Block::Text("hello there".to_string())] }
    );
}

#[test]
fn debug_of_messages_hides_tool_arguments_results_and_opaque_content() {
    let blocks = vec![
        Block::ToolUse { id: "a".into(), name: "run_command".into(), arguments: serde_json::json!({"c": "hunter2"}) },
        Block::ToolResult { id: "a".into(), text: "hunter2".into(), is_error: false },
        Block::Opaque { provider: ProviderKind::Anthropic, json: serde_json::json!({"c": "hunter2"}) },
    ];
    let events = [
        crate::TurnEvent::ToolCall {
            id: "a".into(),
            name: "run_command".into(),
            arguments: serde_json::json!("hunter2"),
        },
        crate::TurnEvent::Opaque(serde_json::json!("hunter2")),
    ];
    let shown = format!("{:?} {events:?}", Message { role: Role::Assistant, content: blocks });
    assert!(shown.contains("run_command") && !shown.contains("hunter2"), "{shown}");
}

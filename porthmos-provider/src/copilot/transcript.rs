use crate::{Block, Message, Role};

/// A new session has no history, so earlier turns go in as labelled text.
pub(super) fn render(messages: &[Message]) -> String {
    if let [only] = messages
        && only.role == Role::User
        && let [Block::Text(text)] = only.content.as_slice()
    {
        return text.clone();
    }
    let mut out = String::from("The conversation so far, restored. Continue it; do not repeat finished tool calls.\n");
    for message in messages {
        for block in &message.content {
            let line = match block {
                Block::Text(text) if message.role == Role::User => format!("\n[user]\n{text}\n"),
                Block::Text(text) => format!("\n[assistant]\n{text}\n"),
                Block::ToolUse { id, name, arguments } => {
                    format!("\n[assistant called {name} ({id}) with {arguments}]\n")
                }
                Block::ToolResult { id, text, is_error: false } => format!("\n[tool result] ({id})\n{text}\n"),
                Block::ToolResult { id, text, is_error: true } => format!("\n[tool error] ({id})\n{text}\n"),
                Block::Opaque { .. } => continue,
            };
            out.push_str(&line);
        }
    }
    out
}

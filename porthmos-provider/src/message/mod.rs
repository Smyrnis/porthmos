use serde::{Deserialize, Serialize};

use crate::ProviderKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub enum Block {
    Text(String),
    ToolUse { id: String, name: String, arguments: serde_json::Value },
    ToolResult { id: String, text: String, is_error: bool },
    Opaque { provider: ProviderKind, json: serde_json::Value },
}

impl std::fmt::Debug for Block {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => formatter.debug_tuple("Text").field(text).finish(),
            Self::ToolUse { id, name, .. } => {
                formatter.debug_struct("ToolUse").field("id", id).field("name", name).finish_non_exhaustive()
            }
            Self::ToolResult { id, is_error, .. } => {
                formatter.debug_struct("ToolResult").field("id", id).field("is_error", is_error).finish_non_exhaustive()
            }
            Self::Opaque { provider, .. } => {
                formatter.debug_struct("Opaque").field("provider", provider).finish_non_exhaustive()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<Block>,
}

impl Message {
    pub fn user_text(text: &str) -> Self {
        Self { role: Role::User, content: vec![Block::Text(text.to_owned())] }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRequest {
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDef>,
    pub max_output_tokens: u32,
}

#[cfg(test)]
mod tests;

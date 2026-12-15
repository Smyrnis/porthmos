#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    Refusal,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub enum TurnEvent {
    TextDelta(String),
    ToolCall {
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    Opaque(serde_json::Value),
    Usage(Usage),
    /// The model that answered, when the service chooses it.
    Model(String),
    Done(StopReason),
}

impl std::fmt::Debug for TurnEvent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TextDelta(text) => formatter.debug_tuple("TextDelta").field(text).finish(),
            Self::ToolCall { id, name, .. } => {
                formatter.debug_struct("ToolCall").field("id", id).field("name", name).finish_non_exhaustive()
            }
            Self::Opaque(_) => formatter.write_str("Opaque(..)"),
            Self::Usage(usage) => formatter.debug_tuple("Usage").field(usage).finish(),
            Self::Model(model) => formatter.debug_tuple("Model").field(model).finish(),
            Self::Done(reason) => formatter.debug_tuple("Done").field(reason).finish(),
        }
    }
}

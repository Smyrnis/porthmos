use std::sync::Arc;

use porthmos_provider::{ProviderError, Usage};

use crate::FailureKind;

#[derive(Clone, PartialEq, Eq, Default)]
pub struct ReleasedText(Arc<str>);

impl ReleasedText {
    pub fn new(text: &str) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ReleasedText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "ReleasedText({} bytes)", self.0.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    Released { text: ReleasedText, truncated: bool },
    Withheld,
    Failed(FailureKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    Answered,
    AnswerCutOff,
    Cancelled,
    TurnLimit,
    OutputBudget,
    ContextFull,
    TimedOut,
    ToolsUnavailable,
    RepeatedFailure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    TextDelta(String),
    ToolStarted { id: String, name: String, arguments: serde_json::Value },
    ToolResultHeld { id: String },
    ToolFinished { id: String, outcome: ToolOutcome },
    Usage { turn: Usage, run_input_last: u64, run_output: u64 },
    Finished(FinishReason),
    Failed(ProviderError),
}

#[cfg(test)]
mod tests;

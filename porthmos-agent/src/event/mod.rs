use std::sync::Arc;

use porthmos_provider::{ProviderError, Usage};

use crate::{Approval, FailureKind};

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

#[derive(Clone, PartialEq, Eq)]
pub enum AgentEvent {
    TextDelta(String),
    ToolStarted {
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    ToolResultHeld {
        id: String,
    },
    Compacted {
        removed: usize,
    },
    ToolFinished {
        id: String,
        outcome: ToolOutcome,
        status: Option<u32>,
        approval: Option<Approval>,
        reason: Option<String>,
    },
    Usage {
        turn: Usage,
        run_input_last: u64,
        run_output: u64,
        limit: u64,
    },
    /// The model that answered, when the provider chooses it.
    Model(String),
    Finished(FinishReason),
    Failed(ProviderError),
}

impl std::fmt::Debug for AgentEvent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TextDelta(text) => formatter.debug_tuple("TextDelta").field(text).finish(),
            Self::ToolStarted { id, name, .. } => {
                formatter.debug_struct("ToolStarted").field("id", id).field("name", name).finish_non_exhaustive()
            }
            Self::Compacted { removed } => formatter.debug_struct("Compacted").field("removed", removed).finish(),
            Self::ToolResultHeld { id } => formatter.debug_struct("ToolResultHeld").field("id", id).finish(),
            Self::ToolFinished { id, outcome, status, approval, reason } => formatter
                .debug_struct("ToolFinished")
                .field("id", id)
                .field("outcome", outcome)
                .field("status", status)
                .field("approval", approval)
                .field("reason", reason)
                .finish(),
            Self::Usage { turn, run_input_last, run_output, limit } => formatter
                .debug_struct("Usage")
                .field("turn", turn)
                .field("run_input_last", run_input_last)
                .field("run_output", run_output)
                .field("limit", limit)
                .finish(),
            Self::Model(model) => formatter.debug_tuple("Model").field(model).finish(),
            Self::Finished(reason) => formatter.debug_tuple("Finished").field(reason).finish(),
            Self::Failed(error) => formatter.debug_tuple("Failed").field(error).finish(),
        }
    }
}

#[cfg(test)]
mod tests;

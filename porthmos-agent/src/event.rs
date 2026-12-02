use porthmos_provider::{ProviderError, Usage};

use crate::FailureKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    Released { truncated: bool },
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

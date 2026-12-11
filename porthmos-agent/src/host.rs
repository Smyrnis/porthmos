use async_trait::async_trait;
use porthmos_provider::ToolDef;

use crate::CancelToken;

#[derive(Clone, PartialEq, Eq)]
pub struct ToolText {
    pub text: String,
    pub truncated: bool,
    pub status: Option<u32>,
    pub approval: Option<Approval>,
}

impl std::fmt::Debug for ToolText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolText")
            .field("text_bytes", &self.text.len())
            .field("truncated", &self.truncated)
            .field("status", &self.status)
            .field("approval", &self.approval)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Owner,
    Remembered,
    AllowMode,
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureKind {
    Denied,
    Declined,
    Withheld,
    Failed,
    Busy,
    TimedOut,
    Cancelled,
    AuditUnavailable,
    OutcomeUnknown,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFailure {
    pub kind: FailureKind,
    pub message: String,
    pub approval: Option<Approval>,
}

#[async_trait]
pub trait ToolHost: Send + Sync {
    fn tools(&self) -> Vec<ToolDef>;

    fn exclusive(&self, _name: &str) -> bool {
        false
    }

    async fn call(
        &self, name: &str, arguments: serde_json::Value, cancel: CancelToken,
    ) -> Result<ToolText, ToolFailure>;
}

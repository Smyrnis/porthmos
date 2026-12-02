use async_trait::async_trait;
use porthmos_provider::ToolDef;

use crate::CancelToken;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolText {
    pub text: String,
    pub truncated: bool,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFailure {
    pub kind: FailureKind,
    pub message: String,
}

#[async_trait]
pub trait ToolHost: Send + Sync {
    fn tools(&self) -> Vec<ToolDef>;

    async fn call(
        &self, name: &str, arguments: serde_json::Value, cancel: CancelToken,
    ) -> Result<ToolText, ToolFailure>;
}

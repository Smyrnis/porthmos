use std::fmt;

use async_trait::async_trait;
use porthmos_redact::PathRules;
use porthmos_vfs::CommandRunner;
use serde_json::Value;

use crate::arguments::ArgumentError;
use crate::policy::Risk;

pub struct ToolContext<'a> {
    pub runner: &'a dyn CommandRunner,
    pub rules: &'a PathRules,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct FollowUp {
    pub verify: Option<String>,
    pub undo: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub truncated: bool,
    pub status: Option<u32>,
    pub stderr: String,
    pub limit: Option<usize>,
    pub line_limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    Withheld,
    Failed(String),
}

impl fmt::Display for ToolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Withheld => write!(formatter, "the output was withheld"),
            Self::Failed(reason) => write!(formatter, "the tool failed: {reason}"),
        }
    }
}

impl std::error::Error for ToolError {}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn risk(&self) -> Risk;
    fn schema(&self) -> &'static str;
    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError>;
    fn follow_up(&self, _arguments: &Value) -> FollowUp {
        FollowUp::default()
    }
    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError>;
}

#[cfg(test)]
mod tests;

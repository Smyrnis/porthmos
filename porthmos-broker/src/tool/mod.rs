use std::fmt;

use async_trait::async_trait;
use porthmos_redact::PathRules;
use porthmos_vfs::CommandRunner;
use serde_json::Value;

use crate::arguments::{ArgumentError, Arguments};
use crate::caution::{Caution, caution, elevates};
use crate::desk::Desk;
use crate::policy::Risk;

pub struct ToolContext<'a> {
    pub runner: &'a dyn CommandRunner,
    pub rules: &'a PathRules,
    pub desk: Option<&'a dyn Desk>,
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
    fn follow_up(&self, arguments: &Value) -> FollowUp {
        Arguments::new(arguments).and_then(|parsed| parsed.follow_up()).unwrap_or_default()
    }
    fn nested(&self, _arguments: &Value) -> Option<String> {
        None
    }
    fn caution(&self, arguments: &Value) -> Option<Caution> {
        let shown = self.preview(arguments).ok()?;
        caution(&shown).or_else(|| self.nested(arguments).and_then(|inner| caution(&inner)))
    }
    fn elevated(&self, arguments: &Value) -> bool {
        self.preview(arguments).is_ok_and(|shown| elevates(&shown))
    }
    /// What the call would change, worked out from the server as it is now, for the approval card.
    async fn describe_change(&self, _context: &ToolContext<'_>, _arguments: &Value) -> Option<String> {
        None
    }
    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError>;
}

#[cfg(test)]
mod tests;

use async_trait::async_trait;

use crate::CancelToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewRequest<'a> {
    pub tool: &'a str,
    pub text: &'a str,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateDecision {
    Release,
    Withhold,
}

#[async_trait]
pub trait ResultGate: Send + Sync {
    async fn review(&self, request: ReviewRequest<'_>, cancel: CancelToken) -> GateDecision;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AutoRelease;

#[async_trait]
impl ResultGate for AutoRelease {
    async fn review(&self, _request: ReviewRequest<'_>, _cancel: CancelToken) -> GateDecision {
        GateDecision::Release
    }
}

#[cfg(test)]
mod tests;

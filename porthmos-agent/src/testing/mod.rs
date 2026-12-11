use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use porthmos_provider::ToolDef;
pub use porthmos_provider::{Script, ScriptedProvider};

use crate::{CancelToken, FailureKind, GateDecision, ResultGate, ReviewRequest, ToolFailure, ToolHost, ToolText};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCall {
    pub name: String,
    pub arguments: serde_json::Value,
    pub cancelled: bool,
}

#[derive(Debug, Default)]
struct HostState {
    results: HashMap<String, VecDeque<Result<ToolText, ToolFailure>>>,
    delays: HashMap<String, Duration>,
    calls: Vec<RecordedCall>,
    in_flight: usize,
    peak: usize,
    exclusive: HashSet<String>,
    timeline: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct FakeToolHost {
    tools: Vec<ToolDef>,
    state: Arc<Mutex<HostState>>,
}

impl FakeToolHost {
    pub fn new(tools: Vec<ToolDef>) -> Self {
        Self { tools, state: Arc::default() }
    }

    pub fn with_result(self, name: &str, result: Result<ToolText, ToolFailure>) -> Self {
        lock(&self.state).results.entry(name.into()).or_default().push_back(result);
        self
    }

    pub fn with_delay(self, name: &str, delay: Duration) -> Self {
        lock(&self.state).delays.insert(name.into(), delay);
        self
    }

    pub fn with_exclusive(self, name: &str) -> Self {
        lock(&self.state).exclusive.insert(name.into());
        self
    }

    pub fn timeline(&self) -> Vec<String> {
        lock(&self.state).timeline.clone()
    }

    pub fn calls(&self) -> Vec<RecordedCall> {
        lock(&self.state).calls.clone()
    }

    pub fn peak_concurrency(&self) -> usize {
        lock(&self.state).peak
    }
}

#[async_trait]
impl ToolHost for FakeToolHost {
    fn tools(&self) -> Vec<ToolDef> {
        self.tools.clone()
    }

    fn exclusive(&self, name: &str) -> bool {
        lock(&self.state).exclusive.contains(name)
    }

    async fn call(
        &self, name: &str, arguments: serde_json::Value, mut cancel: CancelToken,
    ) -> Result<ToolText, ToolFailure> {
        let (index, delay) = {
            let mut state = lock(&self.state);
            state.calls.push(RecordedCall { name: name.into(), arguments, cancelled: cancel.is_cancelled() });
            state.in_flight += 1;
            state.timeline.push(format!("start {name}"));
            state.peak = state.peak.max(state.in_flight);
            (state.calls.len() - 1, state.delays.get(name).copied())
        };
        if let Some(delay) = delay {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    let mut state = lock(&self.state);
                    state.in_flight -= 1;
                    state.calls[index].cancelled = true;
                    return Err(ToolFailure { kind: FailureKind::Cancelled, message: "cancelled".into(), approval: None });
                }
                _ = tokio::time::sleep(delay) => {}
            }
        }
        let mut state = lock(&self.state);
        state.in_flight -= 1;
        state.timeline.push(format!("end {name}"));
        state.calls[index].cancelled |= cancel.is_cancelled();
        state.results.get_mut(name).and_then(VecDeque::pop_front).unwrap_or_else(|| {
            Err(ToolFailure { kind: FailureKind::Failed, message: "no scripted result".into(), approval: None })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedReview {
    pub tool: String,
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct ScriptedGate {
    decision: GateDecision,
    delay: Option<Duration>,
    reviews: Arc<Mutex<Vec<RecordedReview>>>,
}

impl ScriptedGate {
    pub fn new(decision: GateDecision) -> Self {
        Self { decision, delay: None, reviews: Arc::default() }
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    pub fn reviews(&self) -> Vec<RecordedReview> {
        lock(&self.reviews).clone()
    }
}

#[async_trait]
impl ResultGate for ScriptedGate {
    async fn review(&self, request: ReviewRequest<'_>, mut cancel: CancelToken) -> GateDecision {
        lock(&self.reviews).push(RecordedReview {
            tool: request.tool.into(),
            text: request.text.into(),
            truncated: request.truncated,
        });
        if let Some(delay) = self.delay {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return GateDecision::Withhold,
                _ = tokio::time::sleep(delay) => {}
            }
        }
        self.decision
    }
}

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::stream;

use crate::{
    ErrorKind, Locality, ModelInfo, Provider, ProviderError, ProviderKind, TurnEvent, TurnRequest, TurnStream,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub events: Vec<Result<TurnEvent, ProviderError>>,
    pub delay: Option<Duration>,
}

impl Script {
    pub fn new(events: Vec<Result<TurnEvent, ProviderError>>) -> Self {
        Self { events, delay: None }
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }
}

#[derive(Debug, Default)]
struct State {
    models: Option<Result<Vec<ModelInfo>, ProviderError>>,
    scripts: VecDeque<Script>,
    requests: Vec<TurnRequest>,
}

#[derive(Debug, Clone)]
pub struct ScriptedProvider {
    kind: ProviderKind,
    locality: Locality,
    state: Arc<Mutex<State>>,
}

impl ScriptedProvider {
    pub fn new(kind: ProviderKind, locality: Locality, scripts: Vec<Script>) -> Self {
        let state = State { scripts: scripts.into(), requests: Vec::new(), models: None };
        Self { kind, locality, state: Arc::new(Mutex::new(state)) }
    }

    pub fn with_models(self, models: Result<Vec<ModelInfo>, ProviderError>) -> Self {
        self.state().models = Some(models);
        self
    }

    pub fn with_locality(mut self, locality: Locality) -> Self {
        self.locality = locality;
        self
    }

    pub fn requests(&self) -> Vec<TurnRequest> {
        self.state().requests.clone()
    }

    pub fn turn_count(&self) -> usize {
        self.state().requests.len()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[async_trait]
impl Provider for ScriptedProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn locality(&self) -> Locality {
        self.locality
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let script = {
            let mut state = self.state();
            state.requests.push(request);
            state.scripts.pop_front()
        };
        let Some(Script { events, delay }) = script else {
            return Err(ProviderError::new(ErrorKind::Protocol, None, "scripted provider has no script left"));
        };
        let stream = stream::unfold(VecDeque::from(events), move |mut remaining| async move {
            let next = remaining.pop_front()?;
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
            Some((next, remaining))
        });
        Ok(Box::pin(stream))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.state().models.clone().unwrap_or_else(|| Ok(Vec::new()))
    }
}

#[cfg(test)]
pub(crate) mod server;
#[cfg(test)]
mod tests;

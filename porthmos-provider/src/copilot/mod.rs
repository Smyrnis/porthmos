//! GitHub Copilot keeps the conversation in its own session, while `Provider::turn` is given the
//! whole history every time. A session is reused only when the history grew by exactly the answer
//! it produced plus what it is waiting for.

mod sdk;
mod signin;
mod transcript;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use futures_util::{StreamExt, stream};

use crate::{
    Block, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderKind, Role, ToolDef, TurnEvent,
    TurnRequest, TurnStream,
};

pub use sdk::{SdkRuntime, SdkSettings};
pub use signin::{CopilotEndpoints, DeviceCode, begin_device_sign_in, finish_device_sign_in};

pub const COPILOT_AUTO_MODEL: &str = "auto";
const MAX_LIVE: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSpec {
    pub model: String,
    pub system: String,
    pub tools: Vec<ToolDef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAnswer {
    pub id: String,
    pub text: String,
    pub is_error: bool,
}

#[async_trait]
pub trait CopilotRuntime: Send + Sync {
    async fn open(&self, spec: &SessionSpec) -> Result<Box<dyn CopilotSession>, ProviderError>;
    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError>;
}

/// Dropping a stream returned here must stop the turn behind it.
#[async_trait]
pub trait CopilotSession: Send + Sync {
    async fn send(&self, text: String) -> Result<TurnStream, ProviderError>;
    async fn answer(&self, answers: Vec<ToolAnswer>) -> Result<TurnStream, ProviderError>;
    async fn close(&self);
}

struct Live {
    spec: SessionSpec,
    seen: Vec<Message>,
    pending: Vec<String>,
    session: Box<dyn CopilotSession>,
}

enum Next {
    Say(String),
    Answer(Vec<ToolAnswer>),
}

impl Live {
    /// The history is this session's own, one answer longer.
    fn continues(&self, request: &[Message]) -> bool {
        request.len() == self.seen.len() + 2 && request.starts_with(&self.seen)
    }

    fn next(&self, request: &[Message]) -> Option<Next> {
        let [answer, reply] = &request[self.seen.len()..] else { return None };
        if answer.role != Role::Assistant || reply.role != Role::User {
            return None;
        }
        if self.pending.is_empty() {
            let texts: Option<Vec<&str>> = reply.content.iter().map(text_of).collect();
            return texts.filter(|texts| !texts.is_empty()).map(|texts| Next::Say(texts.join("\n")));
        }
        let answers: Option<Vec<ToolAnswer>> = reply
            .content
            .iter()
            .map(|block| match block {
                Block::ToolResult { id, text, is_error } if self.pending.contains(id) => {
                    Some(ToolAnswer { id: id.clone(), text: text.clone(), is_error: *is_error })
                }
                _ => None,
            })
            .collect();
        answers.filter(|answers| self.pending.iter().all(|id| answers.iter().any(|a| &a.id == id))).map(Next::Answer)
    }
}

fn text_of(block: &Block) -> Option<&str> {
    match block {
        Block::Text(text) => Some(text),
        _ => None,
    }
}

fn close_later(session: Box<dyn CopilotSession>) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(async move { session.close().await });
    }
}

pub struct CopilotSessions {
    runtime: Arc<dyn CopilotRuntime>,
    live: Mutex<Vec<Live>>,
}

impl CopilotSessions {
    pub fn new(runtime: Arc<dyn CopilotRuntime>) -> Self {
        Self { runtime, live: Mutex::new(Vec::new()) }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Live>> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, spec: &SessionSpec, request: &[Message]) -> Option<Live> {
        let mut live = self.lock();
        let at = live.iter().position(|one| one.spec == *spec && one.continues(request))?;
        Some(live.remove(at))
    }

    fn keep(&self, session: Live) {
        let mut live = self.lock();
        live.push(session);
        if live.len() > MAX_LIVE {
            close_later(live.remove(0).session);
        }
    }
}

/// Holds the session while a turn streams; a turn that never finishes closes it.
struct InFlight {
    sessions: Arc<CopilotSessions>,
    live: Option<Live>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if let Some(live) = self.live.take() {
            close_later(live.session);
        }
    }
}

pub struct CopilotProvider {
    sessions: Arc<CopilotSessions>,
}

impl CopilotProvider {
    pub fn new(sessions: Arc<CopilotSessions>) -> Self {
        Self { sessions }
    }

    async fn start(&self, spec: SessionSpec, seen: Vec<Message>) -> Result<(Live, TurnStream), ProviderError> {
        if let Some(live) = self.sessions.take(&spec, &seen) {
            let sent = match live.next(&seen) {
                Some(Next::Say(text)) => Some(live.session.send(text).await),
                Some(Next::Answer(answers)) => Some(live.session.answer(answers).await),
                None => None,
            };
            match sent {
                Some(Ok(stream)) => return Ok((Live { seen, pending: Vec::new(), ..live }, stream)),
                Some(Err(error)) if error.kind != ErrorKind::Network => {
                    live.session.close().await;
                    return Err(error);
                }
                _ => live.session.close().await,
            }
        }
        let session = self.sessions.runtime.open(&spec).await?;
        match session.send(transcript::render(&seen)).await {
            Ok(stream) => Ok((Live { spec, seen, pending: Vec::new(), session }, stream)),
            Err(error) => {
                session.close().await;
                Err(error)
            }
        }
    }
}

#[async_trait]
impl Provider for CopilotProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Copilot
    }

    fn locality(&self) -> Locality {
        Locality::Cloud
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let spec = SessionSpec { model: request.model, system: request.system, tools: request.tools };
        let (live, inner) = self.start(spec, request.messages).await?;
        let in_flight = InFlight { sessions: self.sessions.clone(), live: Some(live) };
        let turn = stream::unfold((inner, in_flight), |(mut inner, mut in_flight)| async move {
            let event = inner.next().await?;
            match &event {
                Ok(TurnEvent::ToolCall { id, .. }) => {
                    if let Some(live) = &mut in_flight.live {
                        live.pending.push(id.clone());
                    }
                }
                Ok(TurnEvent::Done(_)) => {
                    if let Some(live) = in_flight.live.take() {
                        in_flight.sessions.keep(live);
                    }
                }
                _ => {}
            }
            Some((event, (inner, in_flight)))
        });
        Ok(Box::pin(turn))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.sessions.runtime.models().await
    }
}

#[cfg(test)]
mod tests;

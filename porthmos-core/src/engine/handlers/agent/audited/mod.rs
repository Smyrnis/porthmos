use std::sync::Arc;

use futures_util::{StreamExt, stream};
use porthmos_audit::{Entry, Outcome};
use porthmos_broker::{AuditSink, SinkError};
use porthmos_provider::{
    ErrorKind, Locality, ModelInfo, Provider, ProviderError, ProviderId, ProviderKind, TurnEvent, TurnRequest,
    TurnStream, Usage,
};
use porthmos_vfs::async_trait;
use tokio::time::Instant;

use super::record::{agent, label};

const ACTION: &str = "model_turn";
const NOT_SENT: &str = "the audit log could not be written, so the turn was not sent";
pub(super) const NOT_RECORDED: &str = "the audit log could not record the end of the turn";

pub(crate) struct AuditedProvider {
    inner: Arc<dyn Provider>,
    id: ProviderId,
    sink: Arc<dyn AuditSink>,
    connection: String,
    environment: String,
}

impl AuditedProvider {
    pub(crate) fn new(
        inner: Arc<dyn Provider>, id: ProviderId, sink: Arc<dyn AuditSink>, connection: String, environment: String,
    ) -> Self {
        Self { inner, id, sink, connection, environment }
    }
}

fn blocked(text: &str) -> ProviderError {
    ProviderError::new(ErrorKind::Blocked, None, text)
}

struct Trail {
    sink: Arc<dyn AuditSink>,
    connection: String,
    environment: String,
    summary: String,
    started: Instant,
    usage: Usage,
    armed: bool,
}

impl Trail {
    fn write(&self, outcome: Outcome, summary: String) -> Result<(), SinkError> {
        self.sink.append(Entry {
            actor: agent(),
            action: ACTION.to_string(),
            connection: self.connection.clone(),
            environment: self.environment.clone(),
            outcome,
            summary,
            duration_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output_bytes: 0,
            redactions: 0,
        })
    }

    fn request(&mut self) -> Result<(), ProviderError> {
        self.write(Outcome::Requested, self.summary.clone()).map_err(|SinkError| blocked(NOT_SENT))?;
        self.armed = true;
        Ok(())
    }

    fn close(&mut self, outcome: Outcome) -> Result<(), SinkError> {
        self.armed = false;
        let Usage { input_tokens, output_tokens, cached_input_tokens } = self.usage;
        let summary = format!("{} in={input_tokens} out={output_tokens} cached={cached_input_tokens}", self.summary);
        self.write(outcome, summary)
    }

    fn finish<T>(&mut self, outcome: Outcome, result: Result<T, ProviderError>) -> Result<T, ProviderError> {
        match self.close(outcome) {
            Ok(()) => result,
            Err(SinkError) => Err(blocked(NOT_RECORDED)),
        }
    }
}

impl Drop for Trail {
    fn drop(&mut self) {
        if self.armed {
            let outcome = if std::thread::panicking() { Outcome::Failed } else { Outcome::Cancelled };
            let _ = self.close(outcome);
        }
    }
}

fn audited(inner: TurnStream, trail: Trail) -> TurnStream {
    Box::pin(
        stream::unfold(Some((inner, trail)), |state| async move {
            let (mut inner, mut trail) = state?;
            let last = match inner.next().await {
                Some(Ok(TurnEvent::Done(reason))) => trail.finish(Outcome::Ok, Ok(TurnEvent::Done(reason))),
                Some(Err(error)) => trail.finish(Outcome::Failed, Err(error)),
                None => return trail.finish(Outcome::Failed, Ok(())).err().map(|error| (Err(error), None)),
                Some(Ok(event)) => {
                    if let TurnEvent::Usage(usage) = event {
                        trail.usage = usage;
                    }
                    return Some((Ok(event), Some((inner, trail))));
                }
            };
            Some((last, None))
        })
        .fuse(),
    )
}

#[async_trait]
impl Provider for AuditedProvider {
    fn kind(&self) -> ProviderKind {
        self.inner.kind()
    }

    fn locality(&self) -> Locality {
        self.inner.locality()
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        let mut trail = Trail {
            sink: self.sink.clone(),
            connection: self.connection.clone(),
            environment: self.environment.clone(),
            summary: format!(
                "provider={} model={} messages={} tools={}",
                label(&self.id.to_string()),
                label(&request.model),
                request.messages.len(),
                request.tools.len()
            ),
            started: Instant::now(),
            usage: Usage::default(),
            armed: false,
        };
        trail.request()?;
        match self.inner.turn(request).await {
            Ok(inner) => Ok(audited(inner, trail)),
            Err(error) => trail.finish(Outcome::Failed, Err(error)),
        }
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.inner.models().await
    }
}

#[cfg(test)]
mod tests;

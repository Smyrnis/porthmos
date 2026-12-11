use std::sync::Arc;

use porthmos_agent::{CancelToken, GateDecision, ResultGate, ReviewRequest};
use porthmos_audit::{Entry, Outcome};
use porthmos_broker::{AuditSink, ConsentAnswer, Mode, Tier};
use porthmos_vfs::async_trait;

use crate::engine::CardText;

use super::{
    approval::{Approver, Body},
    record::{agent, label},
};

const ACTION: &str = "result_review";

pub(crate) struct CoreResultGate {
    tier: Option<Tier>,
    mode: Mode,
    sink: Arc<dyn AuditSink>,
    connection: String,
    environment: String,
    approver: Approver,
}

impl CoreResultGate {
    pub(crate) fn new(
        tier: Option<Tier>, mode: Mode, sink: Arc<dyn AuditSink>, connection: String, environment: String,
        approver: Approver,
    ) -> Self {
        Self { tier, mode, sink, connection, environment, approver }
    }

    fn entry(&self, request: &ReviewRequest<'_>, outcome: Outcome) -> Entry {
        Entry {
            actor: agent(),
            action: ACTION.to_string(),
            connection: self.connection.clone(),
            environment: self.environment.clone(),
            outcome,
            summary: format!("tool={} bytes={}", label(request.tool), request.text.len()),
            duration_ms: 0,
            output_bytes: 0,
            redactions: 0,
        }
    }
}

struct Unanswered<'a> {
    sink: &'a dyn AuditSink,
    declined: Option<Entry>,
}

impl Drop for Unanswered<'_> {
    fn drop(&mut self) {
        if let Some(declined) = self.declined.take() {
            let _ = self.sink.append(declined);
        }
    }
}

#[async_trait]
impl ResultGate for CoreResultGate {
    async fn review(&self, request: ReviewRequest<'_>, _cancel: CancelToken) -> GateDecision {
        if self.tier != Some(Tier::Prod) && self.mode != Mode::Ask {
            return GateDecision::Release;
        }
        let declined = Some(self.entry(&request, Outcome::Declined));
        let mut unanswered = Unanswered { sink: self.sink.as_ref(), declined };
        let body = Body::Send { text: CardText::new(request.text), truncated: request.truncated };
        if self.approver.ask(request.tool, body).await != ConsentAnswer::Approved {
            return GateDecision::Withhold;
        }
        unanswered.declined = None;
        match self.sink.append(self.entry(&request, Outcome::Approved)) {
            Ok(()) => GateDecision::Release,
            Err(_) => GateDecision::Withhold,
        }
    }
}

#[cfg(test)]
mod tests;

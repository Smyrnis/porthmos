use std::sync::Arc;

use porthmos_agent::{CancelToken, GateDecision, ResultGate, ReviewRequest};
use porthmos_audit::{Entry, Outcome};
use porthmos_broker::{AuditSink, Tier};
use porthmos_vfs::async_trait;

use super::record::{agent, label};

const ACTION: &str = "result_review";

pub(crate) struct CoreResultGate {
    tier: Option<Tier>,
    sink: Arc<dyn AuditSink>,
    connection: String,
    environment: String,
}

impl CoreResultGate {
    pub(crate) fn new(tier: Option<Tier>, sink: Arc<dyn AuditSink>, connection: String, environment: String) -> Self {
        Self { tier, sink, connection, environment }
    }
}

#[async_trait]
impl ResultGate for CoreResultGate {
    async fn review(&self, request: ReviewRequest<'_>, _cancel: CancelToken) -> GateDecision {
        if self.tier != Some(Tier::Prod) {
            return GateDecision::Release;
        }
        let _ = self.sink.append(Entry {
            actor: agent(),
            action: ACTION.to_string(),
            connection: self.connection.clone(),
            environment: self.environment.clone(),
            outcome: Outcome::Declined,
            summary: format!("tool={} bytes={}", label(request.tool), request.text.len()),
            duration_ms: 0,
            output_bytes: 0,
            redactions: 0,
        });
        GateDecision::Withhold
    }
}

#[cfg(test)]
mod tests;

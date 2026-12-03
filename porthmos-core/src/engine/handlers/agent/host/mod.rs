use std::{future::pending, sync::Arc};

use porthmos_agent::{CancelToken, FailureKind, ToolFailure, ToolHost, ToolText};
use porthmos_broker::{Broker, BrokerError, Call, Consent, Tier};
use porthmos_provider::ToolDef;
use porthmos_redact::PathRules;
use porthmos_vfs::{CommandRunner, async_trait};
use tokio::sync::oneshot;

use super::record::agent;

const TOOL_FAILED: &str = "the tool failed";

pub(crate) struct CoreToolHost {
    broker: Arc<Broker>,
    connection: String,
    tier: Option<Tier>,
    runner: Arc<dyn CommandRunner>,
    rules: PathRules,
    consent: Arc<dyn Consent>,
}

impl CoreToolHost {
    pub(crate) fn new(
        broker: Arc<Broker>, connection: String, tier: Option<Tier>, runner: Arc<dyn CommandRunner>, rules: PathRules,
        consent: Arc<dyn Consent>,
    ) -> Self {
        Self { broker, connection, tier, runner, rules, consent }
    }
}

fn failure_of(error: BrokerError) -> ToolFailure {
    let kind = match error {
        BrokerError::Denied(_) => FailureKind::Denied,
        BrokerError::Declined => FailureKind::Declined,
        BrokerError::Withheld => FailureKind::Withheld,
        BrokerError::TimedOut => FailureKind::TimedOut,
        BrokerError::Cancelled => FailureKind::Cancelled,
        BrokerError::AuditUnavailable | BrokerError::AuditWriteFailed => FailureKind::AuditUnavailable,
        BrokerError::UnknownTool | BrokerError::BadArguments(_) | BrokerError::Unsupported | BrokerError::Failed(_) => {
            FailureKind::Failed
        }
    };
    let message = match error {
        BrokerError::Failed(_) => TOOL_FAILED.to_string(),
        other => other.to_string(),
    };
    ToolFailure { kind, message }
}

#[async_trait]
impl ToolHost for CoreToolHost {
    fn tools(&self) -> Vec<ToolDef> {
        self.broker
            .describe(&agent())
            .into_iter()
            .filter_map(|info| match serde_json::from_str(info.schema) {
                Ok(schema) => {
                    Some(ToolDef { name: info.name.to_string(), description: info.description.to_string(), schema })
                }
                Err(_) => {
                    tracing::warn!(tool = info.name, "a tool with an unreadable schema was left out");
                    None
                }
            })
            .collect()
    }

    async fn call(
        &self, name: &str, arguments: serde_json::Value, mut cancel: CancelToken,
    ) -> Result<ToolText, ToolFailure> {
        let (stop, stopped) = oneshot::channel();
        let call = Call {
            actor: agent(),
            connection: &self.connection,
            tier: self.tier,
            tool: name,
            arguments,
            runner: Some(self.runner.as_ref()),
            rules: &self.rules,
            timeout: None,
            output_cap: None,
            cancel: stopped,
        };
        let run = self.broker.run_with(call, self.consent.as_ref());
        let forward = async move {
            cancel.cancelled().await;
            let _ = stop.send(());
            pending().await
        };
        let outcome = tokio::select! {
            outcome = run => outcome,
            outcome = forward => outcome,
        };
        outcome.map(|result| ToolText { text: result.text, truncated: result.truncated }).map_err(failure_of)
    }
}

#[cfg(test)]
mod tests;

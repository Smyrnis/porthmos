use std::{
    future::pending,
    sync::{Arc, OnceLock},
};

use porthmos_agent::{Approval, CancelToken, FailureKind, ToolFailure, ToolHost, ToolText};
use porthmos_broker::{
    ApprovedBy, Broker, BrokerError, Call, Consent, ConsentAnswer, ConsentRequest, Desk, Mode, Tier,
};
use porthmos_provider::ToolDef;
use porthmos_redact::PathRules;
use porthmos_vfs::{CommandRunner, async_trait};
use tokio::sync::oneshot;

use super::record::agent_subject;

pub(crate) mod sudo;

pub(crate) struct CoreToolHost {
    broker: Arc<Broker>,
    connection: String,
    tier: Option<Tier>,
    mode: Mode,
    runner: Arc<dyn CommandRunner>,
    rules: PathRules,
    consent: Arc<dyn Consent>,
    desk: Option<Arc<dyn Desk>>,
    decline_note: Arc<std::sync::Mutex<Option<String>>>,
}

impl CoreToolHost {
    pub(crate) fn new(
        broker: Arc<Broker>, connection: String, tier: Option<Tier>, mode: Mode, runner: Arc<dyn CommandRunner>,
        rules: PathRules, consent: Arc<dyn Consent>,
    ) -> Self {
        Self { broker, connection, tier, mode, runner, rules, consent, desk: None, decline_note: Arc::default() }
    }

    pub(crate) fn with_decline_note(mut self, note: Arc<std::sync::Mutex<Option<String>>>) -> Self {
        self.decline_note = note;
        self
    }

    pub(crate) fn with_desk(mut self, desk: Option<Arc<dyn Desk>>) -> Self {
        self.desk = desk;
        self
    }
}

struct Watched<'a> {
    inner: &'a dyn Consent,
    approved: OnceLock<ApprovedBy>,
}

#[async_trait]
impl Consent for Watched<'_> {
    async fn ask(&self, request: &ConsentRequest) -> ConsentAnswer {
        self.inner.ask(request).await
    }

    fn dispatching(&self, approved: ApprovedBy) {
        let _ = self.approved.set(approved);
    }
}

fn approval_of(approved: ApprovedBy) -> Approval {
    match approved {
        ApprovedBy::Owner => Approval::Owner,
        ApprovedBy::Remembered => Approval::Remembered,
        ApprovedBy::AllowMode => Approval::AllowMode,
        ApprovedBy::Rule => Approval::Rule,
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
        BrokerError::OutcomeUnknown => FailureKind::OutcomeUnknown,
        BrokerError::UnknownTool | BrokerError::BadArguments(_) | BrokerError::Unsupported | BrokerError::Failed(_) => {
            FailureKind::Failed
        }
    };
    let message = match error {
        BrokerError::Failed(reason) => porthmos_redact::redact_text(&reason).text,
        BrokerError::BadArguments(error) => porthmos_redact::redact_text(&error.to_string()).text,
        BrokerError::Declined => String::new(),
        other => other.to_string(),
    };
    ToolFailure { kind, message, approval: None }
}

#[async_trait]
impl ToolHost for CoreToolHost {
    fn exclusive(&self, name: &str) -> bool {
        porthmos_broker::changes_server(name)
    }

    fn tools(&self) -> Vec<ToolDef> {
        self.broker
            .describe(&agent_subject(), Some(self.mode))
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
            subject: agent_subject(),
            connection: &self.connection,
            tier: self.tier,
            tool: name,
            arguments,
            runner: Some(self.runner.as_ref()),
            rules: &self.rules,
            desk: self.desk.as_deref(),
            timeout: None,
            output_cap: None,
            mode: Some(self.mode),
            cancel: stopped,
        };
        let watched = Watched { inner: self.consent.as_ref(), approved: OnceLock::new() };
        let run = self.broker.run_with(call, &watched);
        let forward = async move {
            cancel.cancelled().await;
            let _ = stop.send(());
            pending().await
        };
        let outcome = tokio::select! {
            outcome = run => outcome,
            outcome = forward => outcome,
        };
        let approval = watched.approved.get().copied().map(approval_of);
        outcome
            .map(|result| ToolText { text: result.text, truncated: result.truncated, status: result.status, approval })
            .map_err(|error| {
                let mut failure = failure_of(error);
                if failure.kind == FailureKind::Declined {
                    failure.message = self
                        .decline_note
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                        .unwrap_or_default();
                }
                ToolFailure { approval, ..failure }
            })
    }
}

#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Duration};

use porthmos_agent::CancelHandle;
use porthmos_audit::{Actor, Outcome};
use porthmos_broker::{
    ArgumentError, Consent, ConsentAnswer, ConsentRequest, DenyReason, Policy, Registry, Risk, Tool, ToolContext,
    ToolError, ToolOutput,
};
use porthmos_vfs::{CommandOutput, testing::FakeRunner};
use serde_json::{Value, json};

use super::*;
use crate::engine::handlers::agent::testing::RecordingSink;

const FILE_PATH: &str = "/srv/app/notes.txt";

struct NeverConsent;

#[async_trait]
impl Consent for NeverConsent {
    async fn ask(&self, _request: &ConsentRequest) -> ConsentAnswer {
        ConsentAnswer::Declined
    }
}

struct Shaped {
    name: &'static str,
    schema: &'static str,
}

#[async_trait]
impl Tool for Shaped {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        "a test tool"
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        self.schema
    }

    fn preview(&self, _arguments: &Value) -> Result<String, ArgumentError> {
        Ok(String::new())
    }

    async fn call(&self, _context: &ToolContext<'_>, _arguments: &Value) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::default())
    }
}

fn broker(registry: Registry, sink: Arc<RecordingSink>) -> Arc<Broker> {
    Arc::new(Broker::new(registry, Policy::default(), sink, Arc::new(NeverConsent), Duration::from_secs(1)))
}

fn reading_runner() -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.respond_with(|command| {
        let stdout = if command.starts_with("p=") { format!("{FILE_PATH}\n") } else { "notes\n".to_string() };
        Ok(CommandOutput { stdout: stdout.into_bytes(), stderr: Vec::new(), status: Some(0) })
    });
    runner
}

fn host(broker: Arc<Broker>, tier: Option<Tier>, runner: Arc<FakeRunner>) -> CoreToolHost {
    let rules = PathRules::new(&[]);
    CoreToolHost::new(broker, "box".to_string(), tier, Mode::Auto, runner, rules, Arc::new(NeverConsent))
}

#[test]
fn the_tool_host_maps_each_broker_error_to_the_right_failure_kind() {
    let reason = ["hidden", "-reason"].concat();
    let cases = [
        (BrokerError::UnknownTool, FailureKind::Failed),
        (BrokerError::BadArguments(ArgumentError::Missing("path".to_string())), FailureKind::Failed),
        (BrokerError::Denied(DenyReason::ToolDenied), FailureKind::Denied),
        (BrokerError::Denied(DenyReason::ToolNotAllowed), FailureKind::Denied),
        (BrokerError::Denied(DenyReason::ConnectionDenied), FailureKind::Denied),
        (BrokerError::Denied(DenyReason::RiskNotPermitted), FailureKind::Denied),
        (BrokerError::Unsupported, FailureKind::Failed),
        (BrokerError::Declined, FailureKind::Declined),
        (BrokerError::AuditUnavailable, FailureKind::AuditUnavailable),
        (BrokerError::AuditWriteFailed, FailureKind::AuditUnavailable),
        (BrokerError::TimedOut, FailureKind::TimedOut),
        (BrokerError::Cancelled, FailureKind::Cancelled),
        (BrokerError::Withheld, FailureKind::Withheld),
        (BrokerError::OutcomeUnknown, FailureKind::OutcomeUnknown),
        (BrokerError::Failed(reason.clone()), FailureKind::Failed),
    ];

    for (error, kind) in cases {
        let shown = format!("{error:?}");
        let failure = failure_of(error);
        assert_eq!(failure.kind, kind, "{shown}");
        assert!(!failure.message.is_empty() || kind == FailureKind::Declined, "{shown}");
    }
}

#[test]
fn a_failed_tool_hands_on_its_reason_with_secrets_removed() {
    let failure = failure_of(BrokerError::Failed("cannot open /srv/app: password=hunter2hunter2 refused".to_string()));

    assert_eq!(failure.kind, FailureKind::Failed);
    assert!(failure.message.contains("cannot open /srv/app"));
    assert!(!failure.message.contains("hunter2hunter2"), "{}", failure.message);
}

#[test]
fn tools_are_the_agents_tools_with_parsed_schemas() {
    let host = host(broker(Registry::standard(), Arc::default()), None, reading_runner());

    let tools = host.tools();

    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert!(names.contains(&"read_file"), "{names:?}");
    assert!(names.contains(&"run_command"), "{names:?}");
    assert!(host.exclusive("run_command") && !host.exclusive("read_file"));
    assert!(tools.iter().all(|tool| tool.schema.is_object() && !tool.description.is_empty()));
}

#[test]
fn a_tool_with_an_unreadable_schema_is_left_out() {
    let mut registry = Registry::empty();
    registry.register(Arc::new(Shaped { name: "broken", schema: "{not json" }));
    registry.register(Arc::new(Shaped { name: "fine", schema: r#"{"type":"object"}"# }));
    let host = host(broker(registry, Arc::default()), None, reading_runner());

    let tools = host.tools();

    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "fine");
    assert_eq!(tools[0].schema, json!({"type": "object"}));
}

#[tokio::test]
async fn a_call_runs_through_the_broker_as_the_assistant() {
    let sink = Arc::new(RecordingSink::default());
    let runner = reading_runner();
    let host = host(broker(Registry::standard(), sink.clone()), Some(Tier::Dev), runner.clone());
    let (_handle, token) = CancelHandle::new();

    let text = host.call("read_file", json!({"path": FILE_PATH}), token).await.expect("the file");

    assert_eq!(text, ToolText { text: "notes\n".to_string(), truncated: false, status: None, approval: None });
    let entries = sink.entries();
    assert_eq!(entries.iter().map(|entry| entry.outcome).collect::<Vec<_>>(), [Outcome::Requested, Outcome::Ok]);
    assert!(entries.iter().all(|entry| entry.actor == Actor::Agent("assistant".to_string())));
    assert!(entries.iter().all(|entry| entry.connection == "box" && entry.environment == "dev"));
}

#[tokio::test]
async fn a_prod_call_is_declined() {
    let host = host(broker(Registry::standard(), Arc::default()), Some(Tier::Prod), reading_runner());
    let (_handle, token) = CancelHandle::new();

    let failure = host.call("read_file", json!({"path": FILE_PATH}), token).await.unwrap_err();

    assert_eq!(failure.kind, FailureKind::Declined);
}

#[tokio::test]
async fn cancelling_the_token_cancels_the_broker_call() {
    let sink = Arc::new(RecordingSink::default());
    let runner = reading_runner();
    runner.hang();
    let host = host(broker(Registry::standard(), sink.clone()), None, runner.clone());
    let (handle, token) = CancelHandle::new();

    let call = host.call("read_file", json!({"path": FILE_PATH}), token);
    let cancel = async {
        while runner.calls() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        handle.cancel();
    };
    let (failure, ()) = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(call, cancel) })
        .await
        .expect("the call ends after the cancel");

    assert_eq!(failure.unwrap_err().kind, FailureKind::Cancelled);
    let outcomes: Vec<Outcome> = sink.entries().iter().map(|entry| entry.outcome).collect();
    assert_eq!(outcomes, [Outcome::Requested, Outcome::Cancelled]);
}

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use porthmos_audit::{Actor, AuditLog, Entry, Outcome, Verdict, verify};
use porthmos_ops::{OWNER_ROLE, Subject, SubjectKind};
use porthmos_redact::{MAX_INPUT_BYTES, PathRules};
use porthmos_vfs::testing::FakeRunner;
use porthmos_vfs::{CommandOutput, CommandRunner, ProtocolError};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, oneshot};
use tokio::time::Instant;

use super::*;
use crate::arguments::{ArgumentError, Arguments};
use crate::registry::Registry;
use crate::sink::{AuditSink, SinkError};
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};
use porthmos_ops::Caution;
use porthmos_ops::{DenyReason, Mode, Policy, Risk, Tier};

const CONSENT_TIMEOUT: Duration = Duration::from_secs(60);
const SECRET_FILLER: &str = "qqqqqqqq";

type Events = Arc<Mutex<Vec<String>>>;

fn seen(events: &Events) -> Vec<String> {
    events.lock().unwrap().clone()
}

fn github_token() -> String {
    ["gh", "p_", &"q".repeat(36)].concat()
}

fn aws_key() -> String {
    ["AK", "IAABCDEFGHIJKLMNOP"].concat()
}

fn hostile_key() -> String {
    format!("evil\nkey {} {}", github_token(), "x".repeat(10_000))
}

fn agent() -> Subject {
    Subject::agent("diagnostics").with_roles([OWNER_ROLE])
}

fn stdout(text: &[u8]) -> CommandOutput {
    CommandOutput { stdout: text.to_vec(), stderr: b"warning on stderr".to_vec(), status: Some(0) }
}

struct RecordingSink {
    entries: Mutex<Vec<Entry>>,
    attempts: AtomicUsize,
    fail_on: Option<usize>,
    events: Events,
}

impl RecordingSink {
    fn outcomes(&self) -> Vec<Outcome> {
        self.entries.lock().unwrap().iter().map(|entry| entry.outcome).collect()
    }

    fn entries(&self) -> Vec<Entry> {
        self.entries.lock().unwrap().clone()
    }
}

impl AuditSink for RecordingSink {
    fn append(&self, entry: Entry) -> Result<(), SinkError> {
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        self.events.lock().unwrap().push(format!("audit:{:?}", entry.outcome).to_lowercase());
        if self.fail_on == Some(attempt) {
            return Err(SinkError);
        }
        self.entries.lock().unwrap().push(entry);
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Script {
    Answer(bool),
    After(Duration, bool),
    Remembered,
    Never,
}

struct ScriptedConsent {
    script: Script,
    requests: Mutex<Vec<ConsentRequest>>,
    dispatched: Mutex<Vec<ApprovedBy>>,
    runner: Arc<FakeRunner>,
    runner_calls_when_asked: Mutex<Vec<usize>>,
    events: Events,
}

#[async_trait]
impl Consent for ScriptedConsent {
    async fn ask(&self, request: &ConsentRequest) -> ConsentAnswer {
        self.events.lock().unwrap().push("consent".to_string());
        self.requests.lock().unwrap().push(request.clone());
        self.runner_calls_when_asked.lock().unwrap().push(self.runner.calls());
        match self.script {
            Script::Answer(answer) => said(answer),
            Script::After(delay, answer) => {
                tokio::time::sleep(delay).await;
                said(answer)
            }
            Script::Remembered => ConsentAnswer::Remembered,
            Script::Never => std::future::pending().await,
        }
    }

    fn dispatching(&self, approved: ApprovedBy) {
        self.events.lock().unwrap().push("dispatch".to_string());
        self.dispatched.lock().unwrap().push(approved);
    }
}

fn said(yes: bool) -> ConsentAnswer {
    if yes { ConsentAnswer::Approved } else { ConsentAnswer::Declined }
}

struct PanicRunner;

#[async_trait]
impl CommandRunner for PanicRunner {
    async fn run_with_input(&self, command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        panic!("the runner must not be called, got {command}");
    }
}

struct GateRunner {
    started: AtomicUsize,
    gate: Semaphore,
}

#[async_trait]
impl CommandRunner for GateRunner {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        self.gate.acquire().await.expect("the gate stays open").forget();
        Ok(stdout(b"done"))
    }
}

#[derive(Clone, Copy)]
enum Behaviour {
    Run,
    Withhold,
    Fail,
    Panic,
}

struct FakeTool {
    name: &'static str,
    risk: Risk,
    behaviour: Behaviour,
    events: Events,
}

fn path_of(arguments: &Value) -> Result<&str, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["path"])?;
    parsed.text("path", 4096)
}

#[async_trait]
impl Tool for FakeTool {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        "a fake tool"
    }

    fn risk(&self) -> Risk {
        self.risk
    }

    fn schema(&self) -> &'static str {
        r#"{"type":"object"}"#
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        Ok(format!("cat -- {}", path_of(arguments)?))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        self.events.lock().unwrap().push("run".to_string());
        if let Behaviour::Panic = self.behaviour {
            panic!("the fake tool panicked");
        }
        let command = self.preview(arguments).map_err(|_| ToolError::Failed("bad".to_string()))?;
        let output = context
            .runner
            .run(&command)
            .await
            .map_err(|_| ToolError::Failed("the command could not be run".to_string()))?;
        match self.behaviour {
            Behaviour::Run => Ok(ToolOutput {
                text: String::from_utf8_lossy(&output.stdout).into_owned(),
                truncated: false,
                status: output.status,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                ..ToolOutput::default()
            }),
            Behaviour::Withhold => Err(ToolError::Withheld),
            Behaviour::Fail => Err(ToolError::Failed("the command exited with an error".to_string())),
            Behaviour::Panic => unreachable!("the panicking tool never reaches its output"),
        }
    }
}

struct Harness {
    broker: Broker,
    sink: Arc<RecordingSink>,
    consent: Arc<ScriptedConsent>,
    runner: Arc<FakeRunner>,
    events: Events,
    rules: PathRules,
}

struct Setup {
    policy: Policy,
    script: Script,
    fail_on: Option<usize>,
    behaviour: Behaviour,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { policy: Policy::default(), script: Script::Answer(true), fail_on: None, behaviour: Behaviour::Run }
    }
}

fn harness(setup: Setup) -> Harness {
    let events: Events = Arc::default();
    let runner = FakeRunner::new();
    let sink = Arc::new(RecordingSink {
        entries: Mutex::default(),
        attempts: AtomicUsize::new(0),
        fail_on: setup.fail_on,
        events: events.clone(),
    });
    let consent = Arc::new(ScriptedConsent {
        script: setup.script,
        requests: Mutex::default(),
        dispatched: Mutex::default(),
        runner: runner.clone(),
        runner_calls_when_asked: Mutex::default(),
        events: events.clone(),
    });
    let mut registry = Registry::empty();
    registry.register(Arc::new(FakeTool {
        name: "fake_read",
        risk: Risk::Read,
        behaviour: setup.behaviour,
        events: events.clone(),
    }));
    registry.register(Arc::new(FakeTool {
        name: "fake_exec",
        risk: Risk::Execute,
        behaviour: setup.behaviour,
        events: events.clone(),
    }));
    let broker = Broker::new(registry, setup.policy, sink.clone(), consent.clone(), CONSENT_TIMEOUT);
    Harness { broker, sink, consent, runner, events, rules: PathRules::new(&[]) }
}

struct Request<'a> {
    actor: Subject,
    connection: &'a str,
    tier: Option<Tier>,
    tool: &'a str,
    arguments: Value,
    runner: Option<&'a dyn CommandRunner>,
    timeout: Option<Duration>,
    output_cap: Option<usize>,
    mode: Option<Mode>,
}

impl<'a> Request<'a> {
    fn agent(tool: &'a str, arguments: Value, runner: &'a dyn CommandRunner) -> Request<'a> {
        Request {
            actor: agent(),
            connection: "web-1",
            tier: None,
            tool,
            arguments,
            runner: Some(runner),
            timeout: None,
            output_cap: None,
            mode: None,
        }
    }

    fn into_call(self, rules: &'a PathRules) -> (Call<'a>, oneshot::Sender<()>) {
        let (sender, cancel) = oneshot::channel();
        let call = Call {
            subject: self.actor,
            connection: self.connection,
            tier: self.tier,
            tool: self.tool,
            arguments: self.arguments,
            runner: self.runner,
            rules,
            desk: None,
            timeout: self.timeout,
            output_cap: self.output_cap,
            mode: self.mode,
            cancel,
        };
        (call, sender)
    }
}

async fn run(harness: &Harness, request: Request<'_>) -> Result<ToolResult, BrokerError> {
    let (call, _sender) = request.into_call(&harness.rules);
    harness.broker.run(call).await
}

fn read_path() -> Value {
    json!({ "path": "/var/log/app.log" })
}

#[tokio::test]
async fn agent_success_writes_requested_then_ok_and_returns_redacted_text() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(format!("line {}\n", github_token()).as_bytes())));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await.unwrap();
    assert_eq!(result.text, "line [REDACTED:github_token]\n");
    assert_eq!(result.redactions, 1);
    assert!(!result.truncated);
    assert_eq!(result.status, None);
    assert_eq!(result.stderr, "");
    assert_eq!(seen(&harness.events), ["audit:requested", "run", "audit:ok"]);
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Ok]);
    let last = harness.sink.entries().pop().unwrap();
    assert_eq!(last.redactions, 1);
    assert_eq!(last.output_bytes, result.text.len() as u64);
    assert_eq!(harness.runner.commands(), ["cat -- /var/log/app.log"]);
}

#[tokio::test]
async fn denied_call_writes_one_denied_record_and_never_calls_the_runner() {
    let denying = Policy { deny: ["fake_read".to_string()].into(), ..Policy::default() };
    let cases: Vec<(Policy, &str, Value, bool, BrokerError)> = vec![
        (Policy::default(), "no_such_tool", read_path(), true, BrokerError::UnknownTool),
        (
            Policy::default(),
            "fake_read",
            json!({ "path": 7 }),
            true,
            BrokerError::BadArguments(ArgumentError::Invalid("path".into())),
        ),
        (denying, "fake_read", read_path(), true, BrokerError::Denied(DenyReason::ToolDenied)),
        (Policy::default(), "fake_exec", read_path(), true, BrokerError::Denied(DenyReason::RiskNotPermitted)),
        (Policy::default(), "fake_read", read_path(), false, BrokerError::Unsupported),
    ];
    for (policy, tool, arguments, with_runner, expected) in cases {
        let harness = harness(Setup { policy, ..Setup::default() });
        let mut request = Request::agent(tool, arguments, &PanicRunner);
        if !with_runner {
            request.runner = None;
        }
        assert_eq!(run(&harness, request).await, Err(expected.clone()));
        assert_eq!(harness.sink.outcomes(), [Outcome::Denied], "{expected:?}");
        assert_eq!(seen(&harness.events), ["audit:denied"], "{expected:?}");
    }
}

#[tokio::test]
async fn unknown_tool_record_names_the_tool_only_when_it_is_a_plain_identifier() {
    let harness = harness(Setup::default());
    let _ = run(&harness, Request::agent("no_such_tool", read_path(), &PanicRunner)).await;
    let _ = run(&harness, Request::agent(&hostile_key(), read_path(), &PanicRunner)).await;
    let entries = harness.sink.entries();
    assert_eq!(entries[0].action, "no_such_tool");
    assert_eq!(entries[1].action, "(hidden)");
    assert!(!format!("{:?}", entries[1]).contains(SECRET_FILLER));
}

#[tokio::test]
async fn final_record_repeats_action_connection_environment_and_summary() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"fine")));
    let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
    request.tier = Some(Tier::Staging);
    run(&harness, request).await.unwrap();
    let entries = harness.sink.entries();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        assert_eq!(entry.actor, Actor::Agent("diagnostics".to_string()));
        assert_eq!(entry.action, "fake_read");
        assert_eq!(entry.connection, "web-1");
        assert_eq!(entry.environment, "staging");
        assert_eq!(entry.summary, "fake_read path: /var/log/app.log");
    }
}

#[tokio::test]
async fn audit_failure_on_requested_means_nothing_runs() {
    let harness = harness(Setup { fail_on: Some(1), ..Setup::default() });
    let result = run(&harness, Request::agent("fake_read", read_path(), &PanicRunner)).await;
    assert_eq!(result, Err(BrokerError::AuditUnavailable));
    assert_eq!(seen(&harness.events), ["audit:requested"]);
    assert!(harness.sink.entries().is_empty());
}

#[tokio::test]
async fn audit_failure_on_a_denied_record_reports_audit_unavailable() {
    let harness = harness(Setup { fail_on: Some(1), ..Setup::default() });
    let result = run(&harness, Request::agent("fake_exec", read_path(), &PanicRunner)).await;
    assert_eq!(result, Err(BrokerError::AuditUnavailable));
    assert_eq!(seen(&harness.events), ["audit:denied"]);
}

#[tokio::test]
async fn audit_failure_on_final_record_discards_the_result() {
    let harness = harness(Setup { fail_on: Some(2), ..Setup::default() });
    harness.runner.push(Ok(stdout(b"PRIVATE-OUTPUT-MARKER")));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::AuditWriteFailed));
    let error = result.unwrap_err();
    assert!(!format!("{error:?}").contains("PRIVATE-OUTPUT-MARKER"));
    assert!(!error.to_string().contains("PRIVATE-OUTPUT-MARKER"));
    assert_eq!(seen(&harness.events), ["audit:requested", "run", "audit:ok"]);
}

#[tokio::test]
async fn audit_failure_on_a_declined_record_reports_audit_write_failed() {
    let harness = harness(Setup { fail_on: Some(2), script: Script::Answer(false), ..Setup::default() });
    let mut request = Request::agent("fake_read", read_path(), &PanicRunner);
    request.tier = Some(Tier::Prod);
    assert_eq!(run(&harness, request).await, Err(BrokerError::AuditWriteFailed));
    assert_eq!(seen(&harness.events), ["audit:requested", "consent", "audit:declined"]);
}

#[tokio::test]
async fn prod_call_asks_consent_before_any_command_runs() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"fine")));
    let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
    request.tier = Some(Tier::Prod);
    run(&harness, request).await.unwrap();
    assert_eq!(*harness.consent.runner_calls_when_asked.lock().unwrap(), [0]);
    assert_eq!(seen(&harness.events), ["audit:requested", "consent", "audit:approved", "run", "audit:ok"]);
    assert_eq!(harness.runner.calls(), 1);
}

#[tokio::test]
async fn non_prod_calls_never_ask_consent() {
    for tier in [None, Some(Tier::Dev), Some(Tier::Staging)] {
        let harness = harness(Setup { script: Script::Answer(false), ..Setup::default() });
        harness.runner.push(Ok(stdout(b"fine")));
        let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
        request.tier = tier;
        run(&harness, request).await.unwrap();
        assert!(harness.consent.requests.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn declined_consent_writes_declined_and_nothing_runs() {
    let harness = harness(Setup { script: Script::Answer(false), ..Setup::default() });
    let mut request = Request::agent("fake_read", read_path(), &PanicRunner);
    request.tier = Some(Tier::Prod);
    assert_eq!(run(&harness, request).await, Err(BrokerError::Declined));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Declined]);
    assert_eq!(seen(&harness.events), ["audit:requested", "consent", "audit:declined"]);
}

#[tokio::test(start_paused = true)]
async fn consent_timeout_counts_as_declined() {
    let harness = harness(Setup { script: Script::After(Duration::from_secs(3600), true), ..Setup::default() });
    let mut request = Request::agent("fake_read", read_path(), &PanicRunner);
    request.tier = Some(Tier::Prod);
    let started = Instant::now();
    assert_eq!(run(&harness, request).await, Err(BrokerError::Declined));
    assert_eq!(started.elapsed(), CONSENT_TIMEOUT);
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Declined]);
}

#[tokio::test]
async fn consent_card_shows_redacted_arguments_and_the_exact_command() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"fine")));
    let path = format!("/srv/{}", github_token());
    let mut request = Request::agent("fake_read", json!({ "path": path }), &*harness.runner);
    request.tier = Some(Tier::Prod);
    run(&harness, request).await.unwrap();
    let asked = harness.consent.requests.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let card = &asked[0];
    assert_eq!(card.tool, "fake_read");
    assert_eq!(card.connection, "web-1");
    assert_eq!(card.tier, Tier::Prod);
    assert_eq!(card.arguments, r#"{"path":"/srv/[REDACTED:github_token]"}"#);
    assert_eq!(card.command, format!("cat -- {path}"));
}

#[tokio::test]
async fn cancel_while_waiting_for_consent_writes_cancelled_and_nothing_runs() {
    let harness = harness(Setup { script: Script::Never, ..Setup::default() });
    let mut request = Request::agent("fake_read", read_path(), &PanicRunner);
    request.tier = Some(Tier::Prod);
    let (call, sender) = request.into_call(&harness.rules);
    let driver = async {
        while harness.consent.requests.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        sender.send(()).unwrap();
    };
    let (result, ()) = tokio::join!(harness.broker.run(call), driver);
    assert_eq!(result, Err(BrokerError::Cancelled));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Cancelled]);
    assert_eq!(seen(&harness.events), ["audit:requested", "consent", "audit:cancelled"]);
}

#[tokio::test]
async fn a_dropped_cancel_sender_does_not_cancel_the_call() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"fine")));
    let (call, sender) = Request::agent("fake_read", read_path(), &*harness.runner).into_call(&harness.rules);
    drop(sender);
    assert_eq!(harness.broker.run(call).await.unwrap().text, "fine");
}

#[tokio::test]
async fn approved_prod_call_runs_and_returns_the_result() {
    let harness = harness(Setup { script: Script::Answer(true), ..Setup::default() });
    harness.runner.push(Ok(stdout(b"uptime 3 days")));
    let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
    request.tier = Some(Tier::Prod);
    let result = run(&harness, request).await.unwrap();
    assert_eq!(result.text, "uptime 3 days");
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Approved, Outcome::Ok]);
    assert!(harness.sink.entries().iter().all(|entry| entry.environment == "prod"));
}

#[tokio::test(start_paused = true)]
async fn timeout_ends_the_call_writes_failed_and_returns_timed_out() {
    let harness = harness(Setup::default());
    harness.runner.hang();
    let started = Instant::now();
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::TimedOut));
    assert_eq!(started.elapsed(), Duration::from_secs(30));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Failed]);
}

#[tokio::test]
async fn cancel_during_run_writes_cancelled() {
    let harness = harness(Setup::default());
    harness.runner.hang();
    let (call, sender) = Request::agent("fake_read", read_path(), &*harness.runner).into_call(&harness.rules);
    let driver = async {
        while harness.runner.calls() == 0 {
            tokio::task::yield_now().await;
        }
        sender.send(()).unwrap();
    };
    let (result, ()) = tokio::join!(harness.broker.run(call), driver);
    assert_eq!(result, Err(BrokerError::Cancelled));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Cancelled]);
}

#[tokio::test(start_paused = true)]
async fn requested_timeout_is_clamped_to_the_policy_maximum() {
    for (requested, expected) in [(3600, 120), (5, 5)] {
        let harness = harness(Setup::default());
        harness.runner.hang();
        let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
        request.timeout = Some(Duration::from_secs(requested));
        let started = Instant::now();
        assert_eq!(run(&harness, request).await, Err(BrokerError::TimedOut));
        assert_eq!(started.elapsed(), Duration::from_secs(expected));
    }
}

#[tokio::test]
async fn a_fifth_simultaneous_agent_call_on_one_connection_waits_for_a_free_slot() {
    let harness = harness(Setup::default());
    let gate = GateRunner { started: AtomicUsize::new(0), gate: Semaphore::new(0) };
    let mut calls = Vec::new();
    for connection in ["web-1", "web-1", "web-1", "web-1", "web-1", "db-1"] {
        let mut request = Request::agent("fake_read", read_path(), &gate);
        request.connection = connection;
        calls.push(request.into_call(&harness.rules));
    }
    let (calls, _senders): (Vec<_>, Vec<_>) = calls.into_iter().unzip();
    let started = || gate.started.load(Ordering::SeqCst);
    let driver = async {
        while started() < 5 {
            tokio::task::yield_now().await;
        }
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(started(), 5, "four calls on web-1 and one on db-1 run, the fifth on web-1 waits");
        gate.gate.add_permits(1);
        while started() < 6 {
            tokio::task::yield_now().await;
        }
        gate.gate.add_permits(10);
    };
    let [a, b, c, d, e, f]: [Call<'_>; 6] = calls.try_into().ok().expect("six calls");
    let broker = &harness.broker;
    let (ra, rb, rc, rd, re, rf, ()) =
        tokio::join!(broker.run(a), broker.run(b), broker.run(c), broker.run(d), broker.run(e), broker.run(f), driver);
    assert!([ra, rb, rc, rd, re, rf].iter().all(Result::is_ok));
}

#[tokio::test]
async fn cancel_while_waiting_for_a_connection_slot_writes_cancelled_and_never_runs() {
    let harness = harness(Setup::default());
    let gate = GateRunner { started: AtomicUsize::new(0), gate: Semaphore::new(0) };
    let mut calls = Vec::new();
    for _ in 0..5 {
        calls.push(Request::agent("fake_read", read_path(), &gate).into_call(&harness.rules));
    }
    let (calls, mut senders): (Vec<_>, Vec<_>) = calls.into_iter().unzip();
    let fifth_cancel = senders.pop().unwrap();
    let started = || gate.started.load(Ordering::SeqCst);
    let driver = async {
        while started() < 4 {
            tokio::task::yield_now().await;
        }
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        fifth_cancel.send(()).unwrap();
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        gate.gate.add_permits(10);
    };
    let [a, b, c, d, e]: [Call<'_>; 5] = calls.try_into().ok().expect("five calls");
    let broker = &harness.broker;
    let (ra, rb, rc, rd, re, ()) =
        tokio::join!(broker.run(a), broker.run(b), broker.run(c), broker.run(d), broker.run(e), driver);
    assert!([ra, rb, rc, rd].iter().all(Result::is_ok));
    assert_eq!(re, Err(BrokerError::Cancelled));
    assert_eq!(started(), 4);
    let outcomes = harness.sink.outcomes();
    let count = |wanted: Outcome| outcomes.iter().filter(|outcome| **outcome == wanted).count();
    assert_eq!((count(Outcome::Requested), count(Outcome::Ok), count(Outcome::Cancelled)), (5, 4, 1));
    assert_eq!(outcomes.len(), 10);
}

#[tokio::test]
async fn dropping_the_call_while_it_runs_writes_cancelled() {
    let harness = harness(Setup::default());
    harness.runner.hang();
    let (call, _sender) = Request::agent("fake_read", read_path(), &*harness.runner).into_call(&harness.rules);
    tokio::select! {
        _ = harness.broker.run(call) => panic!("the hanging call cannot finish"),
        () = async {
            while harness.runner.calls() == 0 {
                tokio::task::yield_now().await;
            }
        } => {}
    }
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Cancelled]);
}

#[tokio::test]
async fn dropping_the_call_while_it_waits_for_consent_writes_cancelled() {
    let harness = harness(Setup { script: Script::Never, ..Setup::default() });
    let request = Request { tier: Some(Tier::Prod), ..Request::agent("fake_read", read_path(), &PanicRunner) };
    let (call, _sender) = request.into_call(&harness.rules);
    tokio::select! {
        _ = harness.broker.run(call) => panic!("consent never answers"),
        () = async {
            while harness.consent.requests.lock().unwrap().is_empty() {
                tokio::task::yield_now().await;
            }
        } => {}
    }
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Cancelled]);
}

#[tokio::test]
async fn dropping_a_call_that_never_passed_the_policy_writes_nothing_more() {
    let harness = harness(Setup::default());
    let _ = run(&harness, Request::agent("fake_exec", read_path(), &PanicRunner)).await;
    assert_eq!(harness.sink.outcomes(), [Outcome::Denied]);
}

#[tokio::test]
async fn a_panicking_tool_writes_one_failed_final_record() {
    let harness = Arc::new(harness(Setup { behaviour: Behaviour::Panic, ..Setup::default() }));
    let rules: &'static PathRules = Box::leak(Box::new(PathRules::new(&[])));
    let shared = harness.clone();
    let joined = tokio::spawn(async move {
        let (call, _sender) = Request::agent("fake_read", read_path(), &PanicRunner).into_call(rules);
        shared.broker.run(call).await
    })
    .await;
    assert!(joined.unwrap_err().is_panic());
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Failed]);
}

#[tokio::test]
async fn every_finished_agent_call_has_exactly_one_final_record() {
    let cases: Vec<(Setup, Option<Tier>, bool)> = vec![
        (Setup::default(), None, false),
        (Setup { behaviour: Behaviour::Fail, ..Setup::default() }, None, false),
        (Setup { behaviour: Behaviour::Withhold, ..Setup::default() }, None, false),
        (Setup { script: Script::Answer(false), ..Setup::default() }, Some(Tier::Prod), false),
        (Setup { fail_on: Some(2), ..Setup::default() }, None, false),
        (Setup::default(), None, true),
    ];
    for (setup, tier, hang) in cases {
        let harness = harness(setup);
        harness.runner.push(Ok(stdout(b"fine")));
        if hang {
            harness.runner.hang();
        }
        let request = Request {
            tier,
            timeout: Some(Duration::from_millis(1)),
            ..Request::agent("fake_read", read_path(), &*harness.runner)
        };
        let _ = run(&harness, request).await;
        let attempts = harness.sink.attempts.load(Ordering::SeqCst);
        assert_eq!(attempts, 2, "{:?}", seen(&harness.events));
    }
}

#[tokio::test]
async fn token_in_output_is_redacted_and_counted_in_the_audit_record() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(format!("a {}\nb {}\n", github_token(), aws_key()).as_bytes())));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await.unwrap();
    assert_eq!(result.text, "a [REDACTED:github_token]\nb [REDACTED:aws_key]\n");
    assert_eq!(result.redactions, 2);
    assert_eq!(harness.sink.entries()[1].redactions, 2);
}

#[tokio::test]
async fn secret_straddling_the_output_cap_never_appears() {
    let policy = Policy { output_cap: 100, ..Policy::default() };
    let harness = harness(Setup { policy, ..Setup::default() });
    let text = format!("{} {} {}", "a".repeat(89), github_token(), "b".repeat(50));
    harness.runner.push(Ok(stdout(text.as_bytes())));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await.unwrap();
    assert!(result.text.len() <= 100);
    assert!(result.truncated);
    assert!(!result.text.contains("qqqq"));
    assert!(!result.text.contains(&["gh", "p_"].concat()));
    assert!(result.text.starts_with(&"a".repeat(89)));
    assert_eq!(harness.sink.entries()[1].output_bytes, result.text.len() as u64);
}

#[tokio::test]
async fn output_cap_cuts_on_a_character_boundary() {
    let policy = Policy { output_cap: 5, ..Policy::default() };
    let harness = harness(Setup { policy, ..Setup::default() });
    harness.runner.push(Ok(stdout("αβγδ".as_bytes())));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await.unwrap();
    assert_eq!(result.text, "αβ");
    assert!(result.truncated);
}

#[tokio::test]
async fn output_with_a_nul_character_is_withheld() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"ELF\0binary PRIVATE-OUTPUT-MARKER")));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::Withheld));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Denied]);
    assert_eq!(harness.sink.entries()[1].output_bytes, 0);
}

#[tokio::test]
async fn output_over_four_mib_is_withheld_whole() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(&vec![b'a'; MAX_INPUT_BYTES + 1])));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::Withheld));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Denied]);
}

#[tokio::test]
async fn withheld_path_error_writes_a_denied_final_record() {
    let harness = harness(Setup { behaviour: Behaviour::Withhold, ..Setup::default() });
    harness.runner.push(Ok(stdout(b"/home/app/.env")));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::Withheld));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Denied]);
}

#[tokio::test]
async fn tool_failure_writes_failed_and_returns_the_reason() {
    let harness = harness(Setup { behaviour: Behaviour::Fail, ..Setup::default() });
    harness.runner.push(Ok(stdout(b"")));
    let result = run(&harness, Request::agent("fake_read", read_path(), &*harness.runner)).await;
    assert_eq!(result, Err(BrokerError::Failed("the command exited with an error".to_string())));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Failed]);
}

#[tokio::test]
async fn audit_entries_never_contain_output_or_argument_values_that_look_secret() {
    let harness = harness(Setup::default());
    let output = format!("{} password=hunter-two {}", github_token(), aws_key());
    harness.runner.push(Ok(stdout(output.as_bytes())));
    let path = format!("/srv/{}/password=hunter-two", github_token());
    run(&harness, Request::agent("fake_read", json!({ "path": path }), &*harness.runner)).await.unwrap();
    let bad = json!({ "path": 1, hostile_key(): github_token() });
    let _ = run(&harness, Request::agent("fake_read", bad, &PanicRunner)).await;
    let entries = harness.sink.entries();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        for field in [&entry.action, &entry.connection, &entry.environment, &entry.summary, &format!("{entry:?}")] {
            for secret in [SECRET_FILLER, "hunter-two", &aws_key()] {
                assert!(!field.contains(secret), "{secret} leaked into {field}");
            }
        }
    }
}

#[tokio::test]
async fn summary_names_the_tool_and_records_the_path_that_was_read() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"fine")));
    run(&harness, Request::agent("fake_read", json!({ "path": "/etc/hosts" }), &*harness.runner)).await.unwrap();
    assert!(harness.sink.entries().iter().all(|entry| entry.summary == "fake_read path: /etc/hosts"));
}

#[tokio::test]
async fn hostile_argument_key_is_hidden_from_the_error_and_the_audit_record() {
    let harness = harness(Setup::default());
    let arguments = json!({ hostile_key(): 1 });
    let error = run(&harness, Request::agent("fake_read", arguments, &PanicRunner)).await.unwrap_err();
    assert_eq!(error, BrokerError::BadArguments(ArgumentError::Unknown("(hidden)".into())));
    for shown in [error.to_string(), format!("{error:?}")] {
        assert!(!shown.contains(SECRET_FILLER), "{shown}");
        assert!(!shown.contains('\n'), "{shown}");
        assert!(shown.chars().count() < 120, "{shown}");
    }
    let entry = harness.sink.entries().pop().unwrap();
    assert_eq!(entry.outcome, Outcome::Denied);
    assert_eq!(entry.summary, "fake_read (hidden); unknown argument `(hidden)`");
}

#[tokio::test]
async fn user_call_skips_redaction_and_consent_and_uses_its_own_timeout_and_cap() {
    let harness = harness(Setup { script: Script::Answer(false), ..Setup::default() });
    let raw = format!("raw {} output", github_token());
    harness.runner.push(Ok(CommandOutput {
        stdout: raw.as_bytes().to_vec(),
        stderr: b"stderr text".to_vec(),
        status: Some(3),
    }));
    let request = Request {
        actor: Subject::user("you").with_roles([OWNER_ROLE]),
        mode: Some(Mode::Allow),
        tier: Some(Tier::Prod),
        output_cap: Some(20),
        ..Request::agent("fake_read", read_path(), &*harness.runner)
    };
    let result = run(&harness, request).await.unwrap();
    assert_eq!(result.text, raw[..20]);
    assert!(result.truncated);
    assert_eq!(result.redactions, 0);
    assert_eq!(result.status, Some(3));
    assert_eq!(result.stderr, "stderr text");
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Ok]);
    assert!(harness.sink.entries().iter().all(|entry| entry.actor == Actor::User));
    assert!(harness.consent.requests.lock().unwrap().is_empty());
    assert_eq!(seen(&harness.events), ["audit:requested", "run", "audit:ok"]);
}

#[tokio::test]
async fn user_call_without_a_cap_returns_the_whole_output() {
    let harness = harness(Setup::default());
    let big = "z".repeat(2 * 1024 * 1024);
    harness.runner.push(Ok(stdout(big.as_bytes())));
    let request = Request {
        actor: Subject::user("you").with_roles([OWNER_ROLE]),
        mode: Some(Mode::Allow),
        ..Request::agent("fake_read", read_path(), &*harness.runner)
    };
    let result = run(&harness, request).await.unwrap();
    assert_eq!(result.text.len(), big.len());
    assert!(!result.truncated);
}

#[tokio::test(start_paused = true)]
async fn user_call_uses_its_own_timeout_even_beyond_the_agent_maximum() {
    let harness = harness(Setup::default());
    harness.runner.hang();
    let request = Request {
        actor: Subject::user("you").with_roles([OWNER_ROLE]),
        mode: Some(Mode::Allow),
        timeout: Some(Duration::from_secs(600)),
        ..Request::agent("fake_read", read_path(), &*harness.runner)
    };
    let started = Instant::now();
    assert_eq!(run(&harness, request).await, Err(BrokerError::TimedOut));
    assert_eq!(started.elapsed(), Duration::from_secs(600));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Failed]);
    assert!(harness.sink.entries().iter().all(|entry| entry.actor == Actor::User));
}

#[tokio::test]
async fn user_call_can_be_cancelled() {
    let harness = harness(Setup::default());
    harness.runner.hang();
    let request = Request {
        actor: Subject::user("you").with_roles([OWNER_ROLE]),
        mode: Some(Mode::Allow),
        ..Request::agent("fake_read", read_path(), &*harness.runner)
    };
    let (call, sender) = request.into_call(&harness.rules);
    let driver = async {
        while harness.runner.calls() == 0 {
            tokio::task::yield_now().await;
        }
        sender.send(()).unwrap();
    };
    let (result, ()) = tokio::join!(harness.broker.run(call), driver);
    assert_eq!(result, Err(BrokerError::Cancelled));
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Cancelled]);
    assert!(harness.sink.entries().iter().all(|entry| entry.actor == Actor::User));
}

#[tokio::test]
async fn user_call_may_run_execute_risk_tools() {
    let harness = harness(Setup::default());
    harness.runner.push(Ok(stdout(b"ran")));
    let request = Request {
        actor: Subject::user("you").with_roles([OWNER_ROLE]),
        mode: Some(Mode::Allow),
        ..Request::agent("fake_exec", read_path(), &*harness.runner)
    };
    assert_eq!(run(&harness, request).await.unwrap().text, "ran");
    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Ok]);
    assert!(harness.sink.entries().iter().all(|entry| entry.actor == Actor::User));
}

#[tokio::test]
async fn user_call_failures_are_audited_as_denied_and_never_call_the_runner() {
    let harness = harness(Setup::default());
    let cases = [
        ("no_such_tool", read_path(), true, BrokerError::UnknownTool),
        ("fake_read", json!([]), true, BrokerError::BadArguments(ArgumentError::NotAnObject)),
        ("fake_read", read_path(), false, BrokerError::Unsupported),
    ];
    for (tool, arguments, with_runner, expected) in cases {
        let mut request = Request {
            actor: Subject::user("you").with_roles([OWNER_ROLE]),
            mode: Some(Mode::Allow),
            ..Request::agent(tool, arguments, &PanicRunner)
        };
        if !with_runner {
            request.runner = None;
        }
        assert_eq!(run(&harness, request).await, Err(expected));
    }
    assert_eq!(harness.sink.outcomes(), [Outcome::Denied; 3]);
    assert!(seen(&harness.events).iter().all(|event| event == "audit:denied"));
}

#[tokio::test]
async fn a_user_without_a_role_is_read_only_and_the_refusal_is_audited() {
    let harness = harness(Setup::default());
    for subject in [Subject::user("you"), Subject::new(SubjectKind::ApiClient, "key1")] {
        let request = Request {
            actor: subject,
            mode: Some(Mode::Allow),
            ..Request::agent("fake_exec", read_path(), &*harness.runner)
        };
        assert_eq!(run(&harness, request).await, Err(BrokerError::Denied(DenyReason::RiskNotPermitted)));
    }
    assert_eq!(harness.sink.outcomes(), [Outcome::Denied; 2]);
    assert_eq!(harness.runner.calls(), 0);
}

#[test]
fn describe_for_agent_excludes_run_command() {
    let events: Events = Arc::default();
    let sink =
        Arc::new(RecordingSink { entries: Mutex::default(), attempts: AtomicUsize::new(0), fail_on: None, events });
    let consent = Arc::new(ScriptedConsent {
        script: Script::Answer(false),
        requests: Mutex::default(),
        dispatched: Mutex::default(),
        runner: FakeRunner::new(),
        runner_calls_when_asked: Mutex::default(),
        events: Arc::default(),
    });
    let broker = Broker::new(Registry::standard(), Policy::default(), sink, consent, CONSENT_TIMEOUT);
    let for_agent: Vec<&str> = broker.describe(&agent(), None).iter().map(|info| info.name).collect();
    assert!(!for_agent.contains(&"run_command"));
    assert_eq!(for_agent.len(), 17);
    let for_user: Vec<&str> = broker
        .describe(&Subject::user("you").with_roles([OWNER_ROLE]), Some(Mode::Allow))
        .iter()
        .map(|info| info.name)
        .collect();
    assert!(for_user.contains(&"run_command"));
}

#[test]
fn broker_error_display_carries_no_values() {
    let errors = [
        (BrokerError::UnknownTool, "the tool is not known"),
        (
            BrokerError::BadArguments(ArgumentError::Missing("path".into())),
            "the arguments are not valid: missing argument `path`",
        ),
        (BrokerError::Denied(DenyReason::ToolDenied), "the policy denied the call: tool_denied"),
        (BrokerError::Unsupported, "this connection cannot run tools"),
        (BrokerError::Declined, "the call was declined"),
        (BrokerError::AuditUnavailable, "the audit log could not be written, so nothing ran"),
        (BrokerError::AuditWriteFailed, "the audit log could not record the result, so it was discarded"),
        (BrokerError::TimedOut, "the call timed out"),
        (BrokerError::Cancelled, "the call was cancelled"),
        (BrokerError::Withheld, "the result was withheld"),
        (
            BrokerError::Failed("the command exited with an error".into()),
            "the tool failed: the command exited with an error",
        ),
    ];
    for (error, text) in errors {
        assert_eq!(error.to_string(), text);
    }
}

fn fixed_clock() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()
}

#[tokio::test]
async fn audit_file_never_contains_secrets_from_arguments_or_output() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("audit.jsonl");
    let log = Arc::new(AuditLog::open(&path, fixed_clock).unwrap());
    let consent = Arc::new(ScriptedConsent {
        script: Script::Answer(true),
        requests: Mutex::default(),
        dispatched: Mutex::default(),
        runner: FakeRunner::new(),
        runner_calls_when_asked: Mutex::default(),
        events: Arc::default(),
    });
    let events: Events = Arc::default();
    let mut registry = Registry::empty();
    registry.register(Arc::new(FakeTool { name: "fake_read", risk: Risk::Read, behaviour: Behaviour::Run, events }));
    let broker = Broker::new(registry, Policy::default(), log, consent, CONSENT_TIMEOUT);
    let runner = FakeRunner::new();
    runner.push(Ok(stdout(format!("{} password=hunter-two", github_token()).as_bytes())));
    let rules = PathRules::new(&[]);
    let secret_path = format!("/srv/{}/password=hunter-two", github_token());
    for (arguments, tier) in
        [(json!({ "path": secret_path }), Some(Tier::Prod)), (json!({ hostile_key(): github_token() }), None)]
    {
        let request = Request { tier, ..Request::agent("fake_read", arguments, &*runner) };
        let (call, _sender) = request.into_call(&rules);
        let _ = broker.run(call).await;
    }
    let bytes = std::fs::read(&path).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for secret in [SECRET_FILLER, "hunter-two", &["gh", "p_"].concat()] {
        assert!(!text.contains(secret), "{secret} leaked into the audit file");
    }
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 4 });
}

struct AlwaysYes(AtomicUsize);

#[async_trait]
impl Consent for AlwaysYes {
    async fn ask(&self, _request: &ConsentRequest) -> ConsentAnswer {
        self.0.fetch_add(1, Ordering::SeqCst);
        ConsentAnswer::Approved
    }
}

#[tokio::test]
async fn run_with_asks_the_given_consent_and_not_the_brokers() {
    let harness = harness(Setup { script: Script::Answer(false), ..Setup::default() });
    harness.runner.push(Ok(stdout(b"fine")));
    let mut request = Request::agent("fake_read", read_path(), &*harness.runner);
    request.tier = Some(Tier::Prod);
    let (call, _sender) = request.into_call(&harness.rules);
    let mine = AlwaysYes(AtomicUsize::new(0));

    let result = harness.broker.run_with(call, &mine).await.unwrap();

    assert_eq!(result.text, "fine");
    assert_eq!(mine.0.load(Ordering::SeqCst), 1);
    assert!(harness.consent.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_approval_that_cannot_be_recorded_runs_nothing() {
    let harness = harness(Setup { fail_on: Some(2), script: Script::Answer(true), ..Setup::default() });
    let mut request = Request::agent("fake_read", read_path(), &PanicRunner);
    request.tier = Some(Tier::Prod);

    assert_eq!(run(&harness, request).await, Err(BrokerError::AuditUnavailable));

    assert_eq!(harness.sink.outcomes(), [Outcome::Requested, Outcome::Failed]);
    assert_eq!(seen(&harness.events), ["audit:requested", "consent", "audit:approved", "audit:failed"]);
}

struct Commands {
    broker: Broker,
    sink: Arc<RecordingSink>,
    consent: Arc<ScriptedConsent>,
    runner: Arc<FakeRunner>,
    events: Events,
    rules: PathRules,
}

fn commands(script: Script, fail_on: Option<usize>) -> Commands {
    let base = harness(Setup { script, fail_on, ..Setup::default() });
    let broker =
        Broker::new(Registry::standard(), Policy::default(), base.sink.clone(), base.consent.clone(), CONSENT_TIMEOUT);
    Commands {
        broker,
        sink: base.sink,
        consent: base.consent,
        runner: base.runner,
        events: base.events,
        rules: base.rules,
    }
}

impl Commands {
    async fn run(&self, command: &str, mode: Option<Mode>, tier: Option<Tier>) -> Result<ToolResult, BrokerError> {
        let request =
            Request { mode, tier, ..Request::agent("run_command", json!({ "command": command }), &*self.runner) };
        let (call, _sender) = request.into_call(&self.rules);
        self.broker.run(call).await
    }

    fn asked(&self) -> Vec<ConsentRequest> {
        self.consent.requests.lock().unwrap().clone()
    }

    fn dispatched(&self) -> Vec<ApprovedBy> {
        self.consent.dispatched.lock().unwrap().clone()
    }

    fn approvals(&self) -> Vec<String> {
        let entries = self.sink.entries().into_iter().filter(|entry| entry.outcome == Outcome::Approved);
        entries.map(|entry| entry.summary).collect()
    }
}

#[tokio::test]
async fn a_destructive_command_asks_under_allow() {
    let commands = commands(Script::Answer(true), None);
    commands.runner.push(Ok(stdout(b"")));

    commands.run("rm -rf /tmp/x", Some(Mode::Allow), None).await.unwrap();

    let asked = commands.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].caution, Some(Caution::Removes));
    assert!(!asked[0].rememberable);
    assert_eq!(asked[0].command, "rm -rf /tmp/x");
    assert_eq!(commands.dispatched(), [ApprovedBy::Owner]);
}

#[tokio::test]
async fn a_remembered_answer_cannot_pass_a_call_that_may_not_be_remembered() {
    let cases = [
        ("rm -rf /tmp/x", Some(Mode::Allow), None),
        ("rm -rf /tmp/x", Some(Mode::Auto), None),
        ("ls", Some(Mode::Ask), None),
        ("ls", Some(Mode::Auto), Some(Tier::Prod)),
    ];
    for (command, mode, tier) in cases {
        let commands = commands(Script::Remembered, None);

        let outcome = commands.run(command, mode, tier).await;

        assert_eq!(outcome, Err(BrokerError::Declined), "{command} {mode:?} {tier:?}");
        assert_eq!(commands.runner.calls(), 0);
        assert!(commands.dispatched().is_empty());
        assert_eq!(commands.sink.outcomes(), [Outcome::Requested, Outcome::Declined]);
    }
}

#[tokio::test]
async fn only_an_ordinary_command_in_auto_and_any_read_are_rememberable() {
    let cases = [
        ("make", Some(Mode::Auto), None, true),
        ("make", Some(Mode::Auto), Some(Tier::Staging), true),
        ("make", Some(Mode::Auto), Some(Tier::Prod), false),
        ("make", Some(Mode::Ask), None, false),
        ("reboot", Some(Mode::Auto), None, false),
    ];
    for (command, mode, tier, rememberable) in cases {
        let commands = commands(Script::Answer(false), None);

        let _ = commands.run(command, mode, tier).await;

        assert_eq!(commands.asked()[0].rememberable, rememberable, "{command} {mode:?} {tier:?}");
    }
    let reading = harness(Setup { script: Script::Answer(false), ..Setup::default() });
    let request = Request {
        mode: Some(Mode::Auto),
        tier: Some(Tier::Prod),
        ..Request::agent("fake_read", read_path(), &*reading.runner)
    };
    let _ = run(&reading, request).await;
    assert!(reading.consent.requests.lock().unwrap()[0].rememberable);
    assert_eq!(reading.consent.requests.lock().unwrap()[0].caution, None);
}

#[tokio::test]
async fn a_command_without_a_card_is_recorded_before_it_runs() {
    let commands = commands(Script::Answer(false), None);
    commands.runner.push(Ok(stdout(b"done")));

    commands.run("systemctl restart nginx", Some(Mode::Allow), None).await.unwrap();

    assert!(commands.asked().is_empty());
    assert_eq!(commands.sink.outcomes(), [Outcome::Requested, Outcome::Approved, Outcome::Ok]);
    assert_eq!(commands.approvals(), ["run_command command: systemctl restart nginx; by allow mode"]);
    assert_eq!(commands.dispatched(), [ApprovedBy::AllowMode]);
    assert_eq!(seen(&commands.events), ["audit:requested", "audit:approved", "dispatch", "audit:ok"]);
}

#[tokio::test]
async fn the_audit_says_who_approved() {
    for (script, by, approved) in [
        (Script::Answer(true), "; by owner", ApprovedBy::Owner),
        (Script::Remembered, "; by remembered", ApprovedBy::Remembered),
    ] {
        let commands = commands(script, None);
        commands.runner.push(Ok(stdout(b"done")));

        commands.run("systemctl restart nginx", Some(Mode::Auto), None).await.unwrap();

        assert!(commands.approvals()[0].ends_with(by), "{:?}", commands.approvals());
        assert_eq!(commands.dispatched(), [approved]);
        assert!(format!("{:?}", commands.sink.entries()).contains("command: systemctl restart nginx"));
    }
}

#[tokio::test]
async fn nothing_runs_when_the_approval_cannot_be_recorded() {
    for (script, mode) in [(Script::Answer(true), Mode::Allow), (Script::Remembered, Mode::Auto)] {
        let commands = commands(script, Some(2));

        let outcome = commands.run("ls", Some(mode), None).await;

        assert_eq!(outcome, Err(BrokerError::AuditUnavailable), "{mode:?}");
        assert_eq!(commands.runner.calls(), 0);
        assert!(commands.dispatched().is_empty());
    }
}

#[test]
fn the_command_tool_is_listed_only_with_a_mode() {
    let commands = commands(Script::Answer(false), None);
    for mode in [Mode::Ask, Mode::Auto, Mode::Allow] {
        let listed = commands.broker.describe(&agent(), Some(mode));
        let command = listed.iter().find(|info| info.name == "run_command").unwrap();
        assert!(!command.description.contains("owner"), "{}", command.description);
    }
    assert!(commands.broker.describe(&agent(), None).iter().all(|info| info.name != "run_command"));
}

#[test]
fn debug_of_a_consent_request_hides_the_command() {
    let request = ConsentRequest {
        elevated: false,
        follow_up: Default::default(),
        tool: "run_command".to_string(),
        connection: "web-1".to_string(),
        tier: Tier::Dev,
        arguments: "{\"command\":\"hunter-two\"}".to_string(),
        command: "hunter-two".to_string(),
        caution: None,
        rememberable: true,
    };
    let shown = format!("{request:?}");
    assert!(shown.contains("web-1") && !shown.contains("hunter-two"), "{shown}");
}

struct SlowRunner(Duration);

#[async_trait]
impl CommandRunner for SlowRunner {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        tokio::time::sleep(self.0).await;
        Ok(stdout(b"slow"))
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_gets_the_longest_timeout() {
    let commands = commands(Script::Answer(false), None);
    for (seconds, expected_ok) in [(100, true), (130, false)] {
        let runner = SlowRunner(Duration::from_secs(seconds));
        let request = Request {
            mode: Some(Mode::Allow),
            ..Request::agent("run_command", json!({ "command": "sleep" }), &runner)
        };
        let (call, _sender) = request.into_call(&commands.rules);

        let outcome = commands.broker.run(call).await;

        assert_eq!(outcome.is_ok(), expected_ok, "{seconds} s: {outcome:?}");
    }
}

fn finished_with(status: u32, error_output: &str, output: &str) -> CommandOutput {
    CommandOutput { stdout: output.into(), stderr: error_output.into(), status: Some(status) }
}

#[tokio::test]
async fn a_command_result_carries_status_error_output_and_output() {
    let cases = [
        (finished_with(2, "boom", "hello"), "exit status: 2\nerror output:\nboom\noutput:\nhello"),
        (finished_with(1, "boom\n", ""), "exit status: 1\nerror output:\nboom\noutput:\n"),
        (finished_with(0, "", "fine\n"), "exit status: 0\noutput:\nfine\n"),
        (
            CommandOutput { stdout: b"cut".to_vec(), stderr: Vec::new(), status: None },
            "exit status: unknown\noutput:\ncut",
        ),
    ];
    for (output, text) in cases {
        let status = output.status;
        let commands = commands(Script::Answer(false), None);
        commands.runner.push(Ok(output));

        let result = commands.run("make", Some(Mode::Allow), None).await.unwrap();

        assert_eq!(result.text, text);
        assert_eq!(result.status, status);
        assert_eq!(commands.sink.entries().pop().unwrap().output_bytes, text.len() as u64);
    }
}

#[tokio::test]
async fn error_output_is_redacted_like_output() {
    let commands = commands(Script::Answer(false), None);
    commands.runner.push(Ok(finished_with(1, &github_token(), &aws_key())));

    let result = commands.run("make", Some(Mode::Allow), None).await.unwrap();

    assert!(!result.text.contains(&github_token()) && !result.text.contains(&aws_key()), "{}", result.text);
    assert_eq!(result.redactions, 2);
    assert_eq!(result.stderr, "");
}

#[tokio::test]
async fn a_stream_that_cannot_be_redacted_withholds_the_whole_result() {
    for (error_output, output) in [("nul\0", "fine"), ("fine", "nul\0")] {
        let commands = commands(Script::Answer(false), None);
        commands.runner.push(Ok(finished_with(0, error_output, output)));

        let outcome = commands.run("make", Some(Mode::Allow), None).await;

        assert_eq!(outcome, Err(BrokerError::Withheld));
    }
}

#[tokio::test]
async fn huge_output_keeps_the_status_and_error_output() {
    let commands = commands(Script::Answer(false), None);
    let noise = "e".repeat(20_000);
    commands.runner.push(Ok(finished_with(3, &noise, &"o".repeat(2 * 1024 * 1024))));

    let result = commands.run("make", Some(Mode::Allow), None).await.unwrap();

    let head = format!("exit status: 3\nerror output:\n{}\noutput:\no", "e".repeat(8192));
    assert!(result.text.starts_with(&head));
    assert_eq!(result.text.len(), 1024 * 1024);
    assert!(result.truncated);
}

#[tokio::test(start_paused = true)]
async fn a_command_that_fails_or_times_out_has_an_unknown_outcome() {
    let failing = commands(Script::Answer(false), None);
    failing.runner.push(Err(ProtocolError::new(porthmos_vfs::ErrorKind::Other, std::io::Error::other("gone"))));
    let outcome = failing.run("make", Some(Mode::Allow), None).await;
    assert_eq!(outcome, Err(BrokerError::OutcomeUnknown));
    assert_eq!(failing.sink.outcomes().last(), Some(&Outcome::Failed));
    assert_eq!(last_summary(&failing.sink), "run_command command: make; by allow mode; outcome unknown");

    let slow = commands(Script::Answer(false), None);
    slow.runner.hang();
    let outcome = slow.run("make", Some(Mode::Allow), None).await;
    assert_eq!(outcome, Err(BrokerError::OutcomeUnknown));
    assert_eq!(slow.sink.outcomes().last(), Some(&Outcome::Failed));
}

#[tokio::test]
async fn cancelling_a_command_is_unknown_only_once_it_was_sent() {
    for sent in [true, false] {
        let commands = commands(Script::Never, None);
        commands.runner.hang();
        let mode = if sent { Mode::Allow } else { Mode::Auto };
        let request = Request {
            mode: Some(mode),
            ..Request::agent("run_command", json!({ "command": "make" }), &*commands.runner)
        };
        let (call, sender) = request.into_call(&commands.rules);
        let driver = async {
            while sent && commands.runner.calls() == 0 || !sent && commands.asked().is_empty() {
                tokio::task::yield_now().await;
            }
            sender.send(()).unwrap();
        };

        let (outcome, ()) = tokio::join!(commands.broker.run(call), driver);

        let expected = if sent { BrokerError::OutcomeUnknown } else { BrokerError::Cancelled };
        assert_eq!(outcome, Err(expected));
        assert_eq!(commands.sink.outcomes().last(), Some(&Outcome::Cancelled));
        assert_eq!(last_summary(&commands.sink).ends_with("; outcome unknown"), sent);
    }
}

fn last_summary(sink: &RecordingSink) -> String {
    sink.entries().pop().expect("an audit entry").summary
}

#[tokio::test]
async fn a_dropped_command_is_recorded_with_an_unknown_outcome() {
    let commands = commands(Script::Never, None);
    commands.runner.hang();
    let request = Request {
        mode: Some(Mode::Allow),
        ..Request::agent("run_command", json!({ "command": "make" }), &*commands.runner)
    };
    let (call, _sender) = request.into_call(&commands.rules);
    let mut running = Box::pin(commands.broker.run(call));
    while commands.runner.calls() == 0 {
        tokio::select! {
            biased;
            outcome = &mut running => panic!("{outcome:?}"),
            () = tokio::task::yield_now() => {}
        }
    }

    drop(running);

    assert_eq!(commands.sink.outcomes().last(), Some(&Outcome::Cancelled));
    assert_eq!(last_summary(&commands.sink), "run_command command: make; by allow mode; outcome unknown");
}

#[test]
fn debug_of_a_tool_result_hides_the_output() {
    let result = ToolResult { text: "hunter-two".into(), stderr: "hunter-two".into(), ..ToolResult::default() };
    assert!(!format!("{result:?}").contains("hunter-two"));
}

fn owner_rules(commands: &Commands) {
    commands.broker.set_command_rules(crate::CommandRules {
        allow: vec!["systemctl restart *".into(), "reboot".into()],
        deny: vec!["systemctl stop *".into()],
    });
}

#[tokio::test]
async fn an_allow_rule_skips_the_card_only_in_auto_off_production() {
    let allowed = commands(Script::Answer(false), None);
    owner_rules(&allowed);
    allowed.runner.push(Ok(stdout(b"done")));

    allowed.run("systemctl restart nginx", Some(Mode::Auto), None).await.unwrap();

    assert!(allowed.asked().is_empty());
    assert_eq!(allowed.approvals(), ["run_command command: systemctl restart nginx; by allow rule"]);
    assert_eq!(allowed.dispatched(), [ApprovedBy::Rule]);

    for (command, mode, tier) in [
        ("systemctl restart nginx", Mode::Ask, None),
        ("systemctl restart nginx", Mode::Auto, Some(Tier::Prod)),
        ("systemctl restart nginx", Mode::Allow, Some(Tier::Prod)),
        ("reboot", Mode::Auto, None),
        ("systemctl restart nginx; id", Mode::Auto, None),
    ] {
        let asked = commands(Script::Answer(false), None);
        owner_rules(&asked);

        let outcome = asked.run(command, Some(mode), tier).await;

        assert!(matches!(outcome, Err(BrokerError::Declined)), "{command} {mode:?} {tier:?}");
        assert_eq!(asked.asked().len(), 1, "{command} {mode:?} {tier:?}");
    }
}

#[tokio::test]
async fn a_deny_rule_refuses_in_every_mode_without_asking_or_running() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Allow] {
        for tier in [None, Some(Tier::Prod)] {
            let denied = commands(Script::Answer(true), None);
            owner_rules(&denied);

            let outcome = denied.run("sudo systemctl stop nginx", Some(mode), tier).await;

            assert!(matches!(outcome, Err(BrokerError::Denied(DenyReason::CommandDenied))), "{mode:?} {tier:?}");
            assert!(denied.asked().is_empty());
            assert!(denied.dispatched().is_empty());
            assert_eq!(denied.sink.outcomes(), [Outcome::Denied]);
        }
    }
}

#[tokio::test]
async fn an_elevated_command_asks_even_in_allow_mode_and_a_plain_one_does_not() {
    for command in ["sudo uptime", "env FOO=1 sudo -n uptime", "sh -c 'sudo uptime'"] {
        let asked = commands(Script::Answer(false), None);

        let outcome = asked.run(command, Some(Mode::Allow), None).await;

        assert!(matches!(outcome, Err(BrokerError::Declined)), "{command}");
        assert_eq!(asked.asked().len(), 1, "{command}");
        assert!(asked.asked()[0].elevated, "{command}");
        assert!(asked.dispatched().is_empty(), "{command}");
    }
    let plain = commands(Script::Answer(false), None);
    plain.runner.push(Ok(stdout(b"up")));

    plain.run("uptime", Some(Mode::Allow), None).await.unwrap();

    assert!(plain.asked().is_empty());
}

#[tokio::test]
async fn a_read_only_command_runs_without_a_card_in_auto_but_still_asks_in_ask_mode_and_on_production() {
    let quiet = commands(Script::Answer(false), None);
    quiet.runner.push(Ok(stdout(b"ok")));
    quiet.run("df -h /", Some(Mode::Auto), None).await.unwrap();
    assert!(quiet.asked().is_empty());
    assert_eq!(quiet.dispatched(), [ApprovedBy::Rule]);

    for (mode, tier) in [(Mode::Ask, None), (Mode::Auto, Some(Tier::Prod))] {
        let asked = commands(Script::Answer(false), None);
        let outcome = asked.run("df -h /", Some(mode), tier).await;
        assert!(matches!(outcome, Err(BrokerError::Declined)), "{mode:?} {tier:?}");
        assert_eq!(asked.asked().len(), 1);
    }
}

#[test]
fn only_a_short_one_line_command_is_shown_exactly_on_a_card() {
    assert!(is_short_command("cat -- /var/log/app.log"));
    assert!(!is_short_command("m() { printf x; }\nm"));
    assert!(!is_short_command(&"x".repeat(201)));
}

#[tokio::test]
async fn a_deny_rule_named_tool_colon_name_switches_that_tool_off() {
    let commands = commands(Script::Answer(true), None);
    commands.broker.set_command_rules(crate::CommandRules { allow: Vec::new(), deny: vec!["tool:run_command".into()] });

    let outcome = commands.run("uptime", Some(Mode::Allow), None).await;

    assert!(matches!(outcome, Err(BrokerError::Denied(DenyReason::ToolDenied))), "{outcome:?}");
    assert!(commands.asked().is_empty());
}

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Poll;
use std::time::Duration;

use futures_util::{FutureExt, StreamExt, stream};
use porthmos_audit::{Actor, Entry, Outcome};
use porthmos_provider::{
    Block, ErrorKind, Locality, Message, ModelInfo, Provider, ProviderError, ProviderId, ProviderKind, Role, Script,
    ScriptedProvider, StopReason, ToolDef, TurnEvent, TurnRequest, TurnStream, Usage,
};
use porthmos_vfs::async_trait;
use serde_json::json;

use super::AuditedProvider;
use crate::engine::handlers::agent::testing::RecordingSink;

type Log = Arc<Mutex<Vec<String>>>;

struct LoggingProvider {
    inner: ScriptedProvider,
    log: Log,
}

impl LoggingProvider {
    fn note(&self, line: &str) {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).push(line.to_string());
    }
}

#[async_trait]
impl Provider for LoggingProvider {
    fn kind(&self) -> ProviderKind {
        self.inner.kind()
    }

    fn locality(&self) -> Locality {
        self.inner.locality()
    }

    async fn turn(&self, request: TurnRequest) -> Result<TurnStream, ProviderError> {
        self.note("provider:turn");
        self.inner.turn(request).await
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        self.note("provider:models");
        Ok(vec![ModelInfo { id: "claude-test".to_string(), display_name: None, ..ModelInfo::default() }])
    }
}

struct PanickingProvider;

#[async_trait]
impl Provider for PanickingProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    fn locality(&self) -> Locality {
        Locality::Cloud
    }

    async fn turn(&self, _request: TurnRequest) -> Result<TurnStream, ProviderError> {
        Ok(Box::pin(stream::poll_fn(|_| -> Poll<Option<Result<TurnEvent, ProviderError>>> {
            panic!("the inner stream panicked")
        })))
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        Ok(Vec::new())
    }
}

struct Fixture {
    provider: AuditedProvider,
    scripted: ScriptedProvider,
    sink: Arc<RecordingSink>,
}

fn fixture(scripts: Vec<Script>) -> Fixture {
    let log = Log::default();
    let scripted = ScriptedProvider::new(ProviderKind::Anthropic, Locality::Cloud, scripts);
    let sink = Arc::new(RecordingSink::with_log(log.clone()));
    let inner = Arc::new(LoggingProvider { inner: scripted.clone(), log });
    let provider = AuditedProvider::new(
        inner,
        ProviderKind::Anthropic.into(),
        sink.clone(),
        "web-1".to_string(),
        "staging".to_string(),
    );
    Fixture { provider, scripted, sink }
}

fn request() -> TurnRequest {
    TurnRequest {
        model: "claude-test".to_string(),
        system: "system".to_string(),
        messages: vec![Message::user_text("hello"), Message::user_text("again")],
        tools: vec![ToolDef { name: "read_file".to_string(), description: "reads".to_string(), schema: json!({}) }],
        max_output_tokens: 1024,
    }
}

fn usage() -> Usage {
    Usage { input_tokens: 120, output_tokens: 30, cached_input_tokens: 100 }
}

fn overloaded() -> ProviderError {
    ProviderError::new(ErrorKind::Overloaded, Some(529), "overloaded")
}

fn answer() -> Vec<Result<TurnEvent, ProviderError>> {
    vec![
        Ok(TurnEvent::TextDelta("hi".to_string())),
        Ok(TurnEvent::Usage(usage())),
        Ok(TurnEvent::Done(StopReason::EndTurn)),
    ]
}

async fn run(provider: &AuditedProvider, request: TurnRequest) -> Vec<Result<TurnEvent, ProviderError>> {
    match provider.turn(request).await {
        Ok(stream) => stream.collect().await,
        Err(error) => vec![Err(error)],
    }
}

fn outcomes(entries: &[Entry]) -> Vec<Outcome> {
    entries.iter().map(|entry| entry.outcome).collect()
}

const REQUESTED: &str = "provider=anthropic model=claude-test messages=2 tools=1";

#[tokio::test]
async fn a_turn_writes_requested_before_the_inner_provider_is_called() {
    let fixture = fixture(vec![Script::new(answer())]);
    run(&fixture.provider, request()).await;
    assert_eq!(fixture.sink.log(), vec!["audit:Requested", "provider:turn", "audit:Ok"]);
}

#[tokio::test]
async fn a_failed_requested_write_blocks_the_turn_and_never_calls_the_provider() {
    let fixture = fixture(vec![Script::new(answer())]);
    fixture.sink.fail_on(Outcome::Requested);
    let Err(error) = fixture.provider.turn(request()).await else { panic!("the turn was not blocked") };
    assert_eq!(error.kind, ErrorKind::Blocked);
    assert_eq!(fixture.scripted.turn_count(), 0);
    assert_eq!(fixture.sink.log(), vec!["audit:Requested"]);
    assert!(fixture.sink.entries().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_normal_turn_writes_exactly_one_final_ok_record_with_counts() {
    let mut events = answer();
    events.push(Ok(TurnEvent::TextDelta("after done".to_string())));
    let fixture = fixture(vec![Script::new(events).with_delay(Duration::from_millis(50))]);
    let received = run(&fixture.provider, request()).await;
    assert_eq!(received, answer());
    let entries = fixture.sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Ok]);
    assert_eq!(entries[0].summary, REQUESTED);
    assert_eq!(entries[0].duration_ms, 0);
    assert_eq!(entries[1].summary, format!("{REQUESTED} in=120 out=30 cached=100"));
    assert_eq!(entries[1].duration_ms, 150);
    for entry in &entries {
        assert_eq!(entry.actor, Actor::Agent("assistant".to_string()));
        assert_eq!(entry.action, "model_turn");
        assert_eq!(entry.output_bytes, 0);
        assert_eq!(entry.redactions, 0);
    }
}

#[tokio::test]
async fn a_provider_error_writes_failed() {
    let fixture = fixture(vec![Script::new(vec![Ok(TurnEvent::TextDelta("hi".to_string())), Err(overloaded())])]);
    let received = run(&fixture.provider, request()).await;
    assert_eq!(received, vec![Ok(TurnEvent::TextDelta("hi".to_string())), Err(overloaded())]);
    let entries = fixture.sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Failed]);
    assert_eq!(entries[1].summary, format!("{REQUESTED} in=0 out=0 cached=0"));

    let refused = run(&fixture.provider, request()).await;
    assert!(matches!(refused.as_slice(), [Err(ProviderError { kind: ErrorKind::Protocol, .. })]));
    let entries = fixture.sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Failed, Outcome::Requested, Outcome::Failed]);
}

#[tokio::test]
async fn a_stream_that_ends_without_done_writes_failed() {
    let fixture = fixture(vec![Script::new(vec![Ok(TurnEvent::Usage(usage()))])]);
    let received = run(&fixture.provider, request()).await;
    assert_eq!(received, vec![Ok(TurnEvent::Usage(usage()))]);
    let entries = fixture.sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Failed]);
    assert_eq!(entries[1].summary, format!("{REQUESTED} in=120 out=30 cached=100"));
}

#[tokio::test]
async fn dropping_the_stream_mid_turn_writes_cancelled() {
    let fixture = fixture(vec![Script::new(answer()), Script::new(answer()), Script::new(answer())]);

    let mut stream = fixture.provider.turn(request()).await.expect("the turn starts");
    assert_eq!(stream.next().await, Some(Ok(TurnEvent::TextDelta("hi".to_string()))));
    drop(stream);
    let entries = fixture.sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Cancelled]);
    assert_eq!(entries[1].summary, format!("{REQUESTED} in=0 out=0 cached=0"));

    drop(fixture.provider.turn(request()).await.expect("the turn starts"));
    assert_eq!(outcomes(&fixture.sink.entries())[2..], [Outcome::Requested, Outcome::Cancelled]);

    let mut stream = fixture.provider.turn(request()).await.expect("the turn starts");
    while stream.next().await.is_some() {}
    drop(stream);
    assert_eq!(outcomes(&fixture.sink.entries())[4..], [Outcome::Requested, Outcome::Ok]);
}

#[tokio::test]
async fn a_panic_while_streaming_writes_failed() {
    let sink = Arc::new(RecordingSink::default());
    let provider = AuditedProvider::new(
        Arc::new(PanickingProvider),
        ProviderKind::Anthropic.into(),
        sink.clone(),
        "web-1".to_string(),
        "dev".to_string(),
    );
    let stream = provider.turn(request()).await.expect("the turn starts");
    let polled = catch_unwind(AssertUnwindSafe(move || {
        let mut stream = stream;
        stream.next().now_or_never()
    }));
    assert!(polled.is_err());
    let entries = sink.entries();
    assert_eq!(outcomes(&entries), vec![Outcome::Requested, Outcome::Failed]);
    assert_eq!(sink.log(), vec!["audit:Requested", "audit:Failed"]);
}

#[tokio::test]
async fn a_failed_final_write_surfaces_blocked() {
    let fixture = fixture(vec![Script::new(answer())]);
    fixture.sink.fail_on(Outcome::Ok);
    let received = run(&fixture.provider, request()).await;
    assert_eq!(received.len(), 3);
    assert_eq!(received[..2], answer()[..2]);
    assert!(matches!(received[2], Err(ProviderError { kind: ErrorKind::Blocked, .. })));
    assert_eq!(fixture.sink.log(), vec!["audit:Requested", "provider:turn", "audit:Ok"]);

    let fixture = fixture_failing_on_failed();
    let received = run(&fixture.provider, request()).await;
    assert_eq!(received.len(), 1);
    assert!(matches!(received[0], Err(ProviderError { kind: ErrorKind::Blocked, .. })));
    assert_eq!(fixture.sink.log(), vec!["audit:Requested", "provider:turn", "audit:Failed"]);

    let fixture = fixture_whose_provider_cannot_start();
    let received = run(&fixture.provider, request()).await;
    assert!(matches!(received.as_slice(), [Err(ProviderError { kind: ErrorKind::Blocked, .. })]));
    assert_eq!(fixture.sink.log(), vec!["audit:Requested", "provider:turn", "audit:Failed"]);
}

fn fixture_whose_provider_cannot_start() -> Fixture {
    let fixture = fixture(Vec::new());
    fixture.sink.fail_on(Outcome::Failed);
    fixture
}

fn fixture_failing_on_failed() -> Fixture {
    let fixture = fixture(vec![Script::new(vec![Err(overloaded())])]);
    fixture.sink.fail_on(Outcome::Failed);
    fixture
}

#[tokio::test]
async fn records_contain_no_message_or_tool_text() {
    let fragments = ["Qx7Lm2Np9", "Rt4Vw8Yz1", "Bc5Df3Gh6"];
    let secret = ["sk-ant-", "api03-", &fragments.concat()].concat();
    let fixture = fixture(vec![
        Script::new(vec![
            Ok(TurnEvent::TextDelta(secret.clone())),
            Ok(TurnEvent::ToolCall {
                id: "t1".to_string(),
                name: "read_file".to_string(),
                arguments: json!({"path": secret}),
            }),
            Ok(TurnEvent::Done(StopReason::ToolUse)),
        ]),
        Script::new(vec![Err(ProviderError::new(ErrorKind::InvalidRequest, Some(400), secret.clone()))]),
        Script::new(answer()),
    ]);
    let mut leaky = request();
    leaky.system = secret.clone();
    leaky.messages.push(Message {
        role: Role::Assistant,
        content: vec![
            Block::Text(secret.clone()),
            Block::ToolUse { id: "t1".to_string(), name: "read_file".to_string(), arguments: json!({"path": secret}) },
        ],
    });
    leaky.messages.push(Message {
        role: Role::User,
        content: vec![Block::ToolResult { id: "t1".to_string(), text: secret.clone(), is_error: false }],
    });
    leaky.tools[0].description = secret.clone();
    run(&fixture.provider, leaky.clone()).await;
    run(&fixture.provider, leaky.clone()).await;
    leaky.model = ["gh", "p_", &fragments.concat(), "aBcDeFgHiJkLmNoPq"].concat();
    run(&fixture.provider, leaky).await;

    let entries = fixture.sink.entries();
    assert_eq!(entries.len(), 6);
    assert!(entries[4].summary.starts_with("provider=anthropic model=(hidden) messages=4 tools=1"));
    for line in entries.iter().map(|entry| format!("{entry:?}")) {
        for fragment in fragments {
            assert!(!line.contains(fragment), "{line}");
        }
    }
}

#[tokio::test]
async fn the_environment_and_connection_are_recorded() {
    let fixture = fixture(vec![Script::new(answer()), Script::new(vec![Err(overloaded())]), Script::new(answer())]);
    run(&fixture.provider, request()).await;
    run(&fixture.provider, request()).await;
    drop(fixture.provider.turn(request()).await.expect("the turn starts"));
    let entries = fixture.sink.entries();
    assert_eq!(entries.len(), 6);
    for entry in entries {
        assert_eq!(entry.connection, "web-1");
        assert_eq!(entry.environment, "staging");
    }
}

#[tokio::test]
async fn models_is_not_audited() {
    let fixture = fixture(Vec::new());
    let models = fixture.provider.models().await.expect("models are listed");
    assert_eq!(models, vec![ModelInfo { id: "claude-test".to_string(), display_name: None, ..ModelInfo::default() }]);
    assert_eq!(fixture.sink.log(), vec!["provider:models"]);
    assert_eq!(fixture.provider.kind(), ProviderKind::Anthropic);
    assert_eq!(fixture.provider.locality(), Locality::Cloud);
}

#[tokio::test]
async fn polling_a_finished_turn_again_yields_nothing_and_writes_nothing() {
    let fixture = fixture(vec![Script::new(answer())]);
    let mut stream = fixture.provider.turn(request()).await.expect("the turn starts");
    while stream.next().await.is_some() {}

    for _ in 0..3 {
        assert!(stream.next().await.is_none());
    }
    assert_eq!(outcomes(&fixture.sink.entries()), vec![Outcome::Requested, Outcome::Ok]);
}

#[tokio::test]
async fn the_audit_summary_names_the_configured_provider() {
    let sink = Arc::new(RecordingSink::with_log(Log::default()));
    let scripted = ScriptedProvider::new(ProviderKind::Compatible, Locality::Cloud, vec![Script::new(answer())]);
    let id = ProviderId::parse("compatible:gateway").expect("an id");
    let provider = AuditedProvider::new(Arc::new(scripted), id, sink.clone(), "web-1".to_string(), String::new());

    run(&provider, request()).await;

    assert!(sink.entries()[0].summary.starts_with("provider=compatible:gateway model=claude-test"));
}

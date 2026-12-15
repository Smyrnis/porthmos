use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use porthmos_audit::{Verdict, verify};
use porthmos_vfs::{
    CommandOutput, CommandRunner, ErrorKind, ProtocolError, async_trait,
    testing::{FakeFs, FakeProtocol, FakeRunner},
};
use tokio::{
    sync::Semaphore,
    time::{Instant, timeout},
};

use super::*;
use crate::{
    Severity,
    config::snippets::Snippets,
    engine::{
        Command, Event, RunId, SessionId, SnippetOutcome, SnippetResult,
        testing::{TestEngine, test_engine as plain_engine},
    },
};

// The owner's calls are audited by the broker, so a run needs an open audit log.
fn test_engine() -> TestEngine {
    let mut t = plain_engine();
    t.engine.open_audit();
    t
}

type Seen = (RunId, String, SnippetOutcome);

fn snip(name: &str, command: &str) -> Snippet {
    Snippet { name: name.to_string(), command: command.to_string(), ..Snippet::default() }
}

fn ok(stdout: &str) -> Result<CommandOutput, ProtocolError> {
    Ok(CommandOutput { stdout: stdout.as_bytes().to_vec(), stderr: Vec::new(), status: Some(0) })
}

fn answering(text: &'static str) -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.respond_with(move |_| ok(text));
    runner
}

struct Stalled;

#[async_trait]
impl CommandRunner for Stalled {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        std::future::pending().await
    }
}

struct Gate {
    running: AtomicUsize,
    peak: AtomicUsize,
    release: Semaphore,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self { running: AtomicUsize::new(0), peak: AtomicUsize::new(0), release: Semaphore::new(0) })
    }
}

struct Parked(Arc<Gate>);

#[async_trait]
impl CommandRunner for Parked {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let now = self.0.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.0.peak.fetch_max(now, Ordering::SeqCst);
        self.0.release.acquire().await.unwrap().forget();
        self.0.running.fetch_sub(1, Ordering::SeqCst);
        ok("done")
    }
}

fn session(t: &mut TestEngine, name: &str, runner: Arc<dyn CommandRunner>) -> SessionId {
    t.add_session_with(name, Arc::new(FakeFs::new().with_runner(runner)))
}

fn seen(events: &[Event]) -> Vec<Seen> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::SnippetRan { run, connection, outcome } => Some((*run, connection.clone(), outcome.clone())),
            _ => None,
        })
        .collect()
}

fn is_final(outcome: &SnippetOutcome) -> bool {
    !matches!(outcome, SnippetOutcome::Connecting | SnippetOutcome::Started)
}

fn finals(events: &[Event]) -> usize {
    seen(events).iter().filter(|(_, _, outcome)| is_final(outcome)).count()
}

fn for_connection(events: &[Event], name: &str) -> Vec<SnippetOutcome> {
    seen(events).into_iter().filter(|(_, connection, _)| connection == name).map(|(_, _, outcome)| outcome).collect()
}

fn started(events: &[Event]) -> usize {
    seen(events).iter().filter(|(_, _, outcome)| *outcome == SnippetOutcome::Started).count()
}

async fn pump(t: &mut TestEngine, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let mut events = t.drain();
    timeout(Duration::from_secs(600), async {
        while !done(&events) {
            tokio::select! {
                event = t.events.recv() => events.push(event.unwrap()),
                internal = t.internal.recv() => t.engine.handle_internal(internal.unwrap()),
            }
        }
    })
    .await
    .expect("the condition is met");
    events
}

async fn quiet(t: &mut TestEngine, span: Duration) -> Vec<Event> {
    let mut events = t.drain();
    let _ = timeout(span, async {
        loop {
            tokio::select! {
                event = t.events.recv() => events.push(event.unwrap()),
                internal = t.internal.recv() => t.engine.handle_internal(internal.unwrap()),
            }
        }
    })
    .await;
    events
}

fn run(t: &mut TestEngine, id: RunId, command: &str, names: &[&str]) {
    let connections = names.iter().map(|name| name.to_string()).collect();
    t.engine.handle_command(Command::RunSnippet { run: id, command: command.to_string(), connections });
}

fn finished<'a>(events: &'a [Seen], name: &str) -> &'a SnippetResult {
    events
        .iter()
        .find_map(|(_, connection, outcome)| match outcome {
            SnippetOutcome::Finished(result) if connection == name => Some(result),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{name} finished: {events:?}"))
}

fn connectable(rows: &[(&str, &str)], protocols: Vec<FakeProtocol>) -> TestEngine {
    let mut t = test_engine();
    std::fs::create_dir_all(&t.engine.host.paths.config_dir).unwrap();
    let mut file = String::new();
    for (name, protocol) in rows {
        file.push_str(&format!("[connections.{name}]\nprotocol = \"{protocol}\"\nhost = \"h\"\nusername = \"u\"\n"));
    }
    std::fs::write(t.engine.host.paths.connections_file(), file).unwrap();
    t.engine.host.protocols = protocols.into_iter().map(|protocol| Arc::new(protocol) as _).collect();
    t
}

fn sftp(runner: Arc<dyn CommandRunner>) -> FakeProtocol {
    FakeProtocol::new(FakeFs::new().with_runner(runner)).with_id("sftp")
}

fn sessions_named(t: &TestEngine, name: &str) -> usize {
    t.engine.book.sessions.values().filter(|live| live.name == name).count()
}

#[tokio::test]
async fn save_publishes_and_persists() {
    let mut t = test_engine();

    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("df", "df -h")) });

    let published = t
        .drain()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::Snippets(list) => Some(list),
            _ => None,
        })
        .expect("the list is published");
    assert_eq!(published.iter().map(|snippet| snippet.name.as_str()).collect::<Vec<_>>(), ["df"]);
    let (loaded, _) = snippets::load(&t.engine.host.paths).unwrap();
    assert_eq!(loaded.get("df").unwrap().command, "df -h");
}

#[tokio::test]
async fn save_can_rename_in_place() {
    let mut t = test_engine();
    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("a", "1")) });
    t.drain();

    t.engine.handle_command(Command::SaveSnippet { original: Some("a".into()), snippet: Box::new(snip("b", "2")) });

    let (loaded, _) = snippets::load(&t.engine.host.paths).unwrap();
    assert!(loaded.get("a").is_none());
    assert_eq!(loaded.get("b").unwrap().command, "2");
}

#[tokio::test]
async fn save_duplicate_reports_an_error_and_changes_nothing() {
    let mut t = test_engine();
    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("df", "df -h")) });
    t.drain();

    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("df", "other")) });

    let events = t.drain();
    assert!(events.iter().any(|event| matches!(event, Event::Notice { severity: Severity::Error, .. })));
    assert!(!events.iter().any(|event| matches!(event, Event::Snippets(_))));
    assert_eq!(t.engine.snippets.get("df").unwrap().command, "df -h");
}

#[tokio::test]
async fn save_reports_an_invalid_snippet_with_its_reason() {
    let mut t = test_engine();

    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("bad", "")) });

    let (severity, text) = t.first_notice().expect("a notice");
    assert_eq!(severity, Severity::Error);
    assert!(text.contains("bad") && text.contains("empty"), "{text}");
    assert_eq!(t.engine.snippets.iter().count(), 0);
}

#[tokio::test]
async fn save_and_delete_are_refused_when_the_file_is_protected() {
    let mut t = test_engine();
    t.engine.snippets = Snippets::protected_for_test();

    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("a", "1")) });
    t.engine.handle_command(Command::DeleteSnippet { name: "a".into() });

    let notices = t.notices();
    assert_eq!(notices.len(), 2);
    assert!(notices.iter().all(|(severity, _)| *severity == Severity::Error));
    assert!(!t.engine.host.paths.snippets_file().exists());
}

#[tokio::test]
async fn delete_removes_and_publishes() {
    let mut t = test_engine();
    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("a", "1")) });
    t.drain();

    t.engine.handle_command(Command::DeleteSnippet { name: "a".into() });

    let list = t
        .drain()
        .into_iter()
        .find_map(|event| match event {
            Event::Snippets(list) => Some(list),
            _ => None,
        })
        .unwrap();
    assert!(list.is_empty());
    assert!(snippets::load(&t.engine.host.paths).unwrap().0.iter().next().is_none());
}

#[tokio::test]
async fn run_sends_exactly_the_resolved_command_to_each_runner_and_returns_each_result() {
    let mut t = test_engine();
    let (one, two) = (FakeRunner::new(), FakeRunner::new());
    one.respond_with(|_| {
        Ok(CommandOutput { stdout: b"one out".to_vec(), stderr: b"one err".to_vec(), status: Some(3) })
    });
    two.respond_with(|_| ok("two out"));
    session(&mut t, "one", one.clone());
    session(&mut t, "two", two.clone());

    run(&mut t, 1, "echo 'a b' ; true", &["one", "two"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 2).await);

    assert_eq!(one.commands(), ["echo 'a b' ; true"]);
    assert_eq!(two.commands(), ["echo 'a b' ; true"]);
    let first = finished(&events, "one");
    assert_eq!((first.status, first.stdout.as_str(), first.stderr.as_str()), (Some(3), "one out", "one err"));
    assert_eq!(finished(&events, "two").stdout, "two out");
}

#[tokio::test]
async fn each_target_reports_started_before_it_finishes() {
    let mut t = test_engine();
    session(&mut t, "one", answering("x"));

    run(&mut t, 7, "x", &["one"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    let outcomes = for_connection(&events, "one");
    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0], SnippetOutcome::Started);
    assert!(matches!(outcomes[1], SnippetOutcome::Finished(_)));
    assert!(seen(&events).iter().all(|(run, _, _)| *run == 7));
}

#[tokio::test]
async fn output_over_the_cap_is_cut_on_a_character_boundary_and_counts_what_is_hidden() {
    let mut t = test_engine();
    let runner = FakeRunner::new();
    let big = "é".repeat(150 * 1024);
    runner.respond_with(move |_| ok(&big));
    session(&mut t, "one", runner);

    run(&mut t, 1, "x", &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);

    let result = finished(&events, "one");
    assert!(result.stdout.len() <= SNIPPET_OUTPUT_CAP);
    assert!(result.stdout.chars().all(|character| character == 'é'));
    assert_eq!(result.stdout.len() + result.stdout_hidden, 300 * 1024);
    assert_eq!(result.stderr_hidden, 0);
}

#[tokio::test]
async fn invalid_utf8_is_replaced_and_not_fatal() {
    let mut t = test_engine();
    let runner = FakeRunner::new();
    runner.respond_with(|_| {
        Ok(CommandOutput { stdout: vec![b'a', 0xff, 0xfe, b'b'], stderr: Vec::new(), status: Some(0) })
    });
    session(&mut t, "one", runner);

    run(&mut t, 1, "x", &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);

    assert_eq!(finished(&events, "one").stdout, "a\u{fffd}\u{fffd}b");
}

#[tokio::test]
async fn control_and_hidden_characters_are_stripped_but_lines_and_tabs_stay() {
    let mut t = test_engine();
    let runner = FakeRunner::new();
    runner.respond_with(|_| ok("a\u{1b}[31mb\r\nc\td\u{202e}e\u{0}f"));
    session(&mut t, "one", runner);

    run(&mut t, 1, "x", &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);

    assert_eq!(finished(&events, "one").stdout, "a[31mb\nc\tdef");
}

#[tokio::test(start_paused = true)]
async fn a_target_times_out_on_its_own_and_the_others_finish_at_once() {
    let mut t = test_engine();
    session(&mut t, "slow", Arc::new(Stalled));
    session(&mut t, "fast", answering("quick"));
    let begun = Instant::now();

    run(&mut t, 1, "x", &["slow", "fast"]);
    let events = pump(&mut t, |events| finals(events) == 2).await;

    assert!(matches!(for_connection(&events, "fast").last(), Some(SnippetOutcome::Finished(_))));
    assert_eq!(for_connection(&events, "slow").last(), Some(&SnippetOutcome::TimedOut));
    assert!(begun.elapsed() >= SNIPPET_TIMEOUT);
}

#[tokio::test]
async fn a_failing_target_does_not_hide_the_others() {
    let mut t = test_engine();
    let broken = FakeRunner::new();
    broken.respond_with(|_| Err(ProtocolError::new(ErrorKind::Connect, anyhow::anyhow!("channel refused"))));
    session(&mut t, "broken", broken);
    session(&mut t, "fine", answering("fine out"));

    run(&mut t, 1, "x", &["broken", "fine"]);
    let events = pump(&mut t, |events| finals(events) == 2).await;

    match for_connection(&events, "broken").last() {
        Some(SnippetOutcome::Failed(message)) => assert!(message.to_string().contains("channel refused")),
        other => panic!("{other:?}"),
    }
    assert!(matches!(for_connection(&events, "fine").last(), Some(SnippetOutcome::Finished(_))));
}

#[tokio::test]
async fn a_connection_that_cannot_run_commands_is_unsupported() {
    let mut t = test_engine();
    t.add_session_with("plain", Arc::new(FakeFs::new()));

    run(&mut t, 1, "x", &["plain"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    assert!(matches!(for_connection(&events, "plain").as_slice(), [SnippetOutcome::Unsupported(_)]));
}

#[tokio::test]
async fn duplicate_names_in_one_request_run_once() {
    let mut t = test_engine();
    let runner = answering("x");
    session(&mut t, "one", runner.clone());

    run(&mut t, 1, "x", &["one", "one", "one"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;
    let rest = quiet(&mut t, Duration::from_millis(50)).await;

    assert_eq!(runner.calls(), 1);
    assert_eq!(finals(&events) + finals(&rest), 1);
}

#[tokio::test]
async fn an_empty_target_list_does_nothing() {
    let mut t = test_engine();

    run(&mut t, 1, "x", &[]);

    assert!(seen(&quiet(&mut t, Duration::from_millis(50)).await).is_empty());
}

#[tokio::test]
async fn two_sessions_of_one_connection_use_the_newest_once() {
    let mut t = test_engine();
    let (old, new) = (answering("old"), answering("new"));
    session(&mut t, "one", old.clone());
    session(&mut t, "one", new.clone());

    run(&mut t, 1, "x", &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);

    assert_eq!((old.calls(), new.calls()), (0, 1));
    assert_eq!(finished(&events, "one").stdout, "new");
}

#[tokio::test]
async fn no_more_than_eight_targets_run_at_once() {
    let mut t = test_engine();
    let gate = Gate::new();
    let names: Vec<String> = (0..10).map(|number| format!("s{number}")).collect();
    for name in &names {
        session(&mut t, name, Arc::new(Parked(gate.clone())));
    }

    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    run(&mut t, 1, "x", &names);
    pump(&mut t, |events| started(events) == 8).await;
    let more = quiet(&mut t, Duration::from_millis(100)).await;

    assert_eq!(started(&more), 0);
    assert_eq!(gate.running.load(Ordering::SeqCst), 8);
    gate.release.add_permits(10);
    let events = pump(&mut t, |events| finals(events) == 10).await;
    assert_eq!(finals(&events), 10);
    assert_eq!(gate.peak.load(Ordering::SeqCst), 8);
}

#[tokio::test]
async fn cancelling_a_run_stops_running_targets_and_keeps_finished_ones() {
    let mut t = test_engine();
    session(&mut t, "done", answering("kept"));
    session(&mut t, "stuck-a", Arc::new(Stalled));
    session(&mut t, "stuck-b", Arc::new(Stalled));
    run(&mut t, 1, "x", &["done", "stuck-a", "stuck-b"]);
    let before = pump(&mut t, |events| finals(events) == 1 && started(events) == 3).await;

    t.engine.handle_command(Command::CancelSnippetRun { run: 1, connection: None });
    let after = t.drain();

    assert!(matches!(for_connection(&before, "done").last(), Some(SnippetOutcome::Finished(_))));
    assert_eq!(for_connection(&after, "stuck-a"), [SnippetOutcome::Cancelled]);
    assert_eq!(for_connection(&after, "stuck-b"), [SnippetOutcome::Cancelled]);
    assert!(for_connection(&after, "done").is_empty());
    let later = quiet(&mut t, Duration::from_millis(50)).await;
    assert_eq!(finals(&later), 0);
}

#[tokio::test]
async fn cancelling_one_target_leaves_the_rest_running() {
    let mut t = test_engine();
    session(&mut t, "a", Arc::new(Stalled));
    session(&mut t, "b", Arc::new(Stalled));
    run(&mut t, 1, "x", &["a", "b"]);
    pump(&mut t, |events| started(events) == 2).await;

    t.engine.handle_command(Command::CancelSnippetRun { run: 1, connection: Some("a".into()) });
    let events = t.drain();

    assert_eq!(for_connection(&events, "a"), [SnippetOutcome::Cancelled]);
    assert!(for_connection(&events, "b").is_empty());
    t.engine.handle_command(Command::CancelSnippetRun { run: 1, connection: None });
    assert_eq!(for_connection(&t.drain(), "b"), [SnippetOutcome::Cancelled]);
}

#[tokio::test]
async fn losing_a_session_mid_run_reports_it_for_that_target_only() {
    let mut t = test_engine();
    let lost = session(&mut t, "lost", Arc::new(Stalled));
    session(&mut t, "other", Arc::new(Stalled));
    run(&mut t, 1, "x", &["lost", "other"]);
    pump(&mut t, |events| started(events) == 2).await;

    t.engine.handle_command(Command::Disconnect { session: lost });
    let events = t.drain();

    assert_eq!(for_connection(&events, "lost"), [SnippetOutcome::ConnectionLost]);
    assert!(for_connection(&events, "other").is_empty());
    t.engine.handle_command(Command::CancelSnippetRun { run: 1, connection: None });
}

#[tokio::test]
async fn an_unconnected_target_connects_first_and_then_runs() {
    let runner = answering("up");
    let mut t = connectable(&[("srv", "sftp")], vec![sftp(runner.clone())]);

    run(&mut t, 1, "uname", &["srv"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    let outcomes = for_connection(&events, "srv");
    assert_eq!(outcomes[0], SnippetOutcome::Connecting);
    assert_eq!(outcomes[1], SnippetOutcome::Started);
    assert!(matches!(outcomes[2], SnippetOutcome::Finished(_)));
    assert_eq!(runner.commands(), ["uname"]);
    assert_eq!(sessions_named(&t, "srv"), 1);
}

#[tokio::test(start_paused = true)]
async fn unconnected_targets_connect_one_at_a_time_in_the_requested_order() {
    let delay = Duration::from_millis(100);
    let mut t = connectable(
        &[("a", "sftp"), ("b", "sftp"), ("c", "sftp")],
        vec![sftp(answering("x")).with_connect_delay(delay)],
    );
    run(&mut t, 1, "x", &["c", "a", "b"]);
    let mut events = t.drain();
    let mut peak = t.engine.book.connecting.len();

    timeout(Duration::from_secs(60), async {
        while finals(&events) < 3 {
            tokio::select! {
                event = t.events.recv() => events.push(event.unwrap()),
                internal = t.internal.recv() => {
                    t.engine.handle_internal(internal.unwrap());
                    peak = peak.max(t.engine.book.connecting.len());
                }
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(peak, 1);
    let order: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            Event::Connected { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["c", "a", "b"]);
}

#[tokio::test(start_paused = true)]
async fn a_command_starts_as_soon_as_its_own_connection_is_up() {
    let delay = Duration::from_millis(100);
    let mut t = connectable(&[("a", "sftp"), ("b", "sftp")], vec![sftp(answering("x")).with_connect_delay(delay)]);

    run(&mut t, 1, "x", &["a", "b"]);
    let events = pump(&mut t, |events| finals(events) == 2).await;

    let position = |wanted: &dyn Fn(&Event) -> bool| events.iter().position(wanted).unwrap();
    let a_started = position(
        &|event| matches!(event, Event::SnippetRan { connection, outcome: SnippetOutcome::Started, .. } if connection == "a"),
    );
    let b_connected = position(&|event| matches!(event, Event::Connected { name, .. } if name == "b"));
    assert!(a_started < b_connected);
}

#[tokio::test]
async fn a_failed_connect_reports_its_reason_and_the_next_target_still_runs() {
    let runner = answering("fine");
    let failing = FakeProtocol::new(FakeFs::new()).with_id("sftp").failing_connect("no route to host");
    let working = FakeProtocol::new(FakeFs::new().with_runner(runner.clone())).with_id("scp");
    let mut t = connectable(&[("down", "sftp"), ("up", "scp")], vec![failing, working]);

    run(&mut t, 1, "x", &["down", "up"]);
    let events = pump(&mut t, |events| finals(events) == 2).await;

    match for_connection(&events, "down").last() {
        Some(SnippetOutcome::ConnectFailed(message)) => assert!(!message.to_string().is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(matches!(for_connection(&events, "up").last(), Some(SnippetOutcome::Finished(_))));
    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn a_connect_cancelled_by_the_user_is_a_connect_failure() {
    let cancelled = FakeProtocol::new(FakeFs::new()).with_id("sftp").failing_with(ErrorKind::Cancelled, "cancelled");
    let mut t = connectable(&[("srv", "sftp")], vec![cancelled]);

    run(&mut t, 1, "x", &["srv"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    assert!(matches!(for_connection(&events, "srv").last(), Some(SnippetOutcome::ConnectFailed(_))));
}

#[tokio::test(start_paused = true)]
async fn cancelling_a_run_drops_targets_still_waiting_to_connect() {
    let delay = Duration::from_millis(100);
    let runner = answering("x");
    let mut t = connectable(&[("a", "sftp"), ("b", "sftp")], vec![sftp(runner.clone()).with_connect_delay(delay)]);
    run(&mut t, 1, "x", &["a", "b"]);

    t.engine.handle_command(Command::CancelSnippetRun { run: 1, connection: None });
    let cancelled = t.drain();
    let later = quiet(&mut t, Duration::from_secs(5)).await;

    assert_eq!(for_connection(&cancelled, "a").last(), Some(&SnippetOutcome::Cancelled));
    assert_eq!(for_connection(&cancelled, "b").last(), Some(&SnippetOutcome::Cancelled));
    assert_eq!(started(&later), 0);
    assert_eq!(runner.calls(), 0);
    assert_eq!(sessions_named(&t, "b"), 0);
}

#[tokio::test(start_paused = true)]
async fn a_target_being_connected_elsewhere_is_waited_for_and_not_connected_twice() {
    let delay = Duration::from_millis(100);
    let runner = answering("x");
    let mut t = connectable(&[("a", "sftp")], vec![sftp(runner.clone()).with_connect_delay(delay)]);
    t.engine.handle_command(Command::Connect { profile: "a".into() });

    run(&mut t, 1, "x", &["a"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    assert!(matches!(for_connection(&events, "a").last(), Some(SnippetOutcome::Finished(_))));
    assert_eq!(sessions_named(&t, "a"), 1);
    assert_eq!(runner.calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn two_runs_waiting_for_one_connection_connect_it_once_and_both_run() {
    let delay = Duration::from_millis(100);
    let runner = answering("x");
    let mut t = connectable(&[("a", "sftp")], vec![sftp(runner.clone()).with_connect_delay(delay)]);

    run(&mut t, 1, "first", &["a"]);
    run(&mut t, 2, "second", &["a"]);
    let events = pump(&mut t, |events| finals(events) == 2).await;

    assert_eq!(sessions_named(&t, "a"), 1);
    let mut commands = runner.commands();
    commands.sort();
    assert_eq!(commands, ["first", "second"]);
    let runs: Vec<RunId> = seen(&events).into_iter().filter(|(_, _, o)| is_final(o)).map(|(run, _, _)| run).collect();
    assert!(runs.contains(&1) && runs.contains(&2));
}

#[tokio::test]
async fn a_protocol_that_cannot_run_commands_is_unsupported_without_connecting() {
    let ftp = FakeProtocol::new(FakeFs::new()).with_id("ftp");
    let mut t = connectable(&[("files", "ftp")], vec![ftp]);

    run(&mut t, 1, "x", &["files"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    assert!(matches!(for_connection(&events, "files").as_slice(), [SnippetOutcome::Unsupported(_)]));
    assert!(t.engine.book.sessions.is_empty());
    assert!(t.engine.book.connecting.is_empty());
}

#[tokio::test]
async fn an_exec_protocol_without_a_runner_is_unsupported_after_connecting() {
    let no_runner = FakeProtocol::new(FakeFs::new()).with_id("sftp");
    let mut t = connectable(&[("srv", "sftp")], vec![no_runner]);

    run(&mut t, 1, "x", &["srv"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    let outcomes = for_connection(&events, "srv");
    assert_eq!(outcomes[0], SnippetOutcome::Connecting);
    assert!(matches!(outcomes.last(), Some(SnippetOutcome::Unsupported(_))));
}

#[tokio::test]
async fn a_name_that_is_not_saved_is_a_connect_failure() {
    let mut t = connectable(&[("srv", "sftp")], vec![sftp(answering("x"))]);

    run(&mut t, 1, "x", &["ghost"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;

    match for_connection(&events, "ghost").as_slice() {
        [SnippetOutcome::ConnectFailed(message)] => assert!(message.to_string().contains("ghost")),
        other => panic!("{other:?}"),
    }
    assert!(t.engine.book.sessions.is_empty());
}

#[tokio::test]
async fn snippet_run_goes_through_the_broker_not_the_runner_directly() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = FakeRunner::new();
    runner.respond_with(|_| ok("out"));
    session(&mut t, "one", runner.clone());

    run(&mut t, 1, "echo 'a b' ; true", &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);
    assert_eq!(runner.commands(), ["echo 'a b' ; true"]);
    assert_eq!(finished(&events, "one").stdout, "out");
    assert_eq!(verify(&t.engine.host.paths.audit_file()).unwrap(), Verdict::Intact { records: 3 });
    let log = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap();
    assert!(log.contains("\"action\":\"snippet\"") && log.contains("echo 'a b' ; true"), "{log}");

    let long = "z".repeat(100_000);
    run(&mut t, 2, &long, &["one"]);
    let events = seen(&pump(&mut t, |events| finals(events) == 1).await);
    assert_eq!(runner.commands().last(), Some(&long));
    assert_eq!(finished(&events, "one").stdout, "out");

    run(&mut t, 3, &"x".repeat(1_048_577), &["one"]);
    let events = pump(&mut t, |events| finals(events) == 1).await;
    match for_connection(&events, "one").last() {
        Some(SnippetOutcome::Failed(message)) => assert!(message.to_string().contains("invalid argument `command`")),
        other => panic!("{other:?}"),
    }
    assert_eq!(runner.commands().len(), 2);
    assert_eq!(verify(&t.engine.host.paths.audit_file()).unwrap(), Verdict::Intact { records: 8 });
}

#[test]
fn the_named_limits_are_the_documented_ones() {
    assert_eq!(SNIPPET_OUTPUT_CAP, 256 * 1024);
    assert_eq!(SNIPPET_TIMEOUT, Duration::from_secs(60));
    assert_eq!(SNIPPET_PARALLEL, 8);
    assert_eq!(snippets::EXEC_PROTOCOLS, ["sftp", "scp"]);
    assert!(snippets::runs_commands("scp") && !snippets::runs_commands("ftp") && !snippets::runs_commands("s3"));
}

#[tokio::test]
async fn export_then_import_brings_the_snippets_back() {
    let mut source = test_engine();
    let mut full = snip("df", "df -h");
    full.folder = "disk".into();
    full.tags = vec!["ops".into()];
    full.defaults.insert("path".into(), "/".into());
    source.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(full.clone()) });
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("out.toml");
    source.engine.handle_command(Command::ExportSnippets { path: path.clone() });

    let mut target = test_engine();
    target.engine.handle_command(Command::ImportSnippets { path });

    assert_eq!(target.engine.snippets.get("df"), Some(&full));
    let (loaded, _) = snippets::load(&target.engine.host.paths).unwrap();
    assert_eq!(loaded.get("df"), Some(&full));
}

#[tokio::test]
async fn import_keeps_existing_snippets_and_skips_bad_ones() {
    let mut t = test_engine();
    t.engine.handle_command(Command::SaveSnippet { original: None, snippet: Box::new(snip("df", "df -h")) });
    t.drain();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("in.toml");
    let text = "[[snippet]]\nname = \"df\"\ncommand = \"rm -rf /\"\n[[snippet]]\nname = \"bad\"\n[[snippet]]\nname = \"up\"\ncommand = \"uptime\"\n";
    std::fs::write(&path, text).unwrap();

    t.engine.handle_command(Command::ImportSnippets { path });

    assert_eq!(t.engine.snippets.get("df").unwrap().command, "df -h");
    assert_eq!(t.engine.snippets.get("up").unwrap().command, "uptime");
    assert_eq!(t.engine.snippets.iter().count(), 2);
    let (severity, notice) = t.first_notice().expect("a summary");
    assert_eq!(severity, Severity::Info);
    assert!(notice.contains("1 added, 1 already there, 1 not valid"), "{notice}");
}

#[tokio::test]
async fn import_of_an_unreadable_file_changes_nothing() {
    let mut t = test_engine();
    let folder = tempfile::tempdir().unwrap();
    let broken = folder.path().join("broken.toml");
    std::fs::write(&broken, "not toml [").unwrap();
    let empty = folder.path().join("empty.toml");
    std::fs::write(&empty, "").unwrap();

    for path in [broken, empty, folder.path().to_path_buf(), folder.path().join("missing")] {
        t.engine.handle_command(Command::ImportSnippets { path });
        let (severity, _) = t.first_notice().expect("an error");
        assert_eq!(severity, Severity::Error);
    }
    assert_eq!(t.engine.snippets.iter().count(), 0);
}

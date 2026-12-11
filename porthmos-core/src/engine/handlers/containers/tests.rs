use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use porthmos_monitor::{
    ContainerRef, ContainerState, ContainerVerb, LogSource, POLL_TIMEOUT, Privilege, change_script,
};
use porthmos_vfs::{
    CommandOutput, CommandRunner, ProtocolError, StreamEnd, async_trait,
    testing::{FakeFs, FakeRunner, ScriptedStream},
};
use tokio::time::{sleep, timeout};

use crate::{
    ContainersState, LogState, Severity,
    engine::{
        Command, Event, SessionId,
        testing::{TestEngine, test_engine},
    },
};

fn token_of(input: &str) -> String {
    let start = input.find("@@").expect("the script names its token") + 2;
    input[start..start + input[start..].find(':').unwrap()].to_string()
}

fn answered(input: &str, access: &str, rows: &str) -> String {
    let t = token_of(input);
    format!("@@{t}:os\nLinux\n@@{t}:access\n{access}\n@@{t}:containers\n{rows}@@{t}:end\n")
}

const ROWS: &str = "aaa\tweb\tnginx\trunning\tUp\t\t\"\"\nbbb\tjob\talpine\texited\tExited (0)\t\t\"\"\n";

fn success(text: String) -> Result<CommandOutput, ProtocolError> {
    Ok(CommandOutput { stdout: text.into_bytes(), stderr: Vec::new(), status: Some(0) })
}

fn exit(status: u32, stderr: &str) -> Result<CommandOutput, ProtocolError> {
    Ok(CommandOutput { stdout: Vec::new(), stderr: stderr.as_bytes().to_vec(), status: Some(status) })
}

fn is_listing(input: &str) -> bool {
    input.contains("m containers")
}

fn is_inspect(input: &str) -> bool {
    input.contains("m inspect")
}

struct Server {
    runner: Arc<FakeRunner>,
    listings: Arc<AtomicUsize>,
}

fn server(
    access: &'static str, other: impl Fn(&str) -> Result<CommandOutput, ProtocolError> + Send + Sync + 'static,
) -> Server {
    let runner = FakeRunner::new();
    let listings = Arc::new(AtomicUsize::new(0));
    let counter = listings.clone();
    runner.respond_with(move |input| {
        if is_listing(input) {
            counter.fetch_add(1, Ordering::SeqCst);
            success(answered(input, access, ROWS))
        } else {
            other(input)
        }
    });
    Server { runner, listings }
}

fn actions(runner: &FakeRunner) -> Vec<String> {
    runner.commands().into_iter().filter(|command| !is_listing(command)).collect()
}

struct Stalled(AtomicUsize);

#[async_trait]
impl CommandRunner for Stalled {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        std::future::pending().await
    }
}

struct SlowAction(Duration);

#[async_trait]
impl CommandRunner for SlowAction {
    async fn run_with_input(&self, _command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let input = String::from_utf8_lossy(input);
        if is_listing(&input) {
            return success(answered(&input, "direct", ROWS));
        }
        sleep(self.0).await;
        success(String::new())
    }
}

struct StalledInspect(AtomicUsize);

#[async_trait]
impl CommandRunner for StalledInspect {
    async fn run_with_input(&self, _command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let input = String::from_utf8_lossy(input);
        if is_listing(&input) {
            return success(answered(&input, "direct", ROWS));
        }
        self.0.fetch_add(1, Ordering::SeqCst);
        std::future::pending().await
    }
}

fn reference(text: &str) -> ContainerRef {
    ContainerRef::new(text).unwrap()
}

fn connect(t: &mut TestEngine, runner: Arc<dyn CommandRunner>) -> SessionId {
    t.add_session_with("prod", Arc::new(FakeFs::new().with_runner(runner)))
}

fn start(t: &mut TestEngine, session: SessionId) {
    t.engine.handle_command(Command::StartContainers { session });
}

fn refresh(t: &mut TestEngine, session: SessionId) {
    t.engine.handle_command(Command::RefreshContainers { session });
}

fn act(t: &mut TestEngine, session: SessionId, container: &str, verb: ContainerVerb) {
    t.engine.handle_command(Command::ContainerAction { session, container: reference(container), verb });
}

fn details(t: &mut TestEngine, session: SessionId, container: &str) {
    t.engine.handle_command(Command::ContainerDetails { session, container: reference(container) });
}

async fn next_event<T>(t: &mut TestEngine, wanted: impl Fn(Event) -> Option<T>) -> T {
    loop {
        let event = timeout(Duration::from_secs(300), async {
            tokio::select! {
                event = t.events.recv() => Some(event.unwrap()),
                internal = t.internal.recv() => { t.engine.handle_internal(internal.unwrap()); None }
            }
        })
        .await
        .expect("an event");
        if let Some(found) = event.and_then(&wanted) {
            return found;
        }
    }
}

async fn next_state(t: &mut TestEngine) -> ContainersState {
    next_event(t, |event| match event {
        Event::Containers { state, .. } => Some(state),
        _ => None,
    })
    .await
}

async fn next_notice(t: &mut TestEngine) -> (Severity, String) {
    next_event(t, |event| match event {
        Event::Notice { severity, message } => Some((severity, message.to_string())),
        _ => None,
    })
    .await
}

async fn with_snapshot(
    access: &'static str, other: impl Fn(&str) -> Result<CommandOutput, ProtocolError> + Send + Sync + 'static,
) -> (TestEngine, Server, SessionId) {
    let mut t = test_engine();
    let fake = server(access, other);
    let session = connect(&mut t, fake.runner.clone());
    start(&mut t, session);
    assert!(matches!(next_state(&mut t).await, ContainersState::Snapshot(_)));
    t.drain();
    (t, fake, session)
}

fn unavailable(state: ContainersState) -> String {
    match state {
        ContainersState::Unavailable(message) => message.to_string(),
        other => panic!("expected unavailable, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn starting_fetches_once_and_a_second_refresh_waits_for_it() {
    let mut t = test_engine();
    let fake = server("direct", |_| success(String::new()));
    let session = connect(&mut t, fake.runner.clone());
    start(&mut t, session);
    refresh(&mut t, session);
    start(&mut t, session);
    let ContainersState::Snapshot(snapshot) = next_state(&mut t).await else { panic!("a snapshot") };
    assert_eq!(snapshot.containers.len(), 2);
    assert_eq!(snapshot.privilege, Privilege::Direct);
    assert_eq!(fake.listings.load(Ordering::SeqCst), 1);
    refresh(&mut t, session);
    next_state(&mut t).await;
    assert_eq!(fake.listings.load(Ordering::SeqCst), 2);
    assert!(fake.runner.commands()[0].contains("sudo -n docker version"));
}

#[tokio::test(start_paused = true)]
async fn each_unavailable_case_reaches_the_panel_with_its_own_words() {
    let mut seen = Vec::new();
    for access in [
        "missing",
        "down",
        "refused",
        "sudofailed\nsudo: a password is required",
        "sudofailed\nme is not in the sudoers file.",
        "sudofailed\nsudo: command not found",
    ] {
        let mut t = test_engine();
        let fake = server(access, |_| success(String::new()));
        let session = connect(&mut t, fake.runner.clone());
        start(&mut t, session);
        seen.push(unavailable(next_state(&mut t).await));
        refresh(&mut t, session);
        next_state(&mut t).await;
        assert_eq!(fake.listings.load(Ordering::SeqCst), 2, "{access:?} can be tried again");
        act(&mut t, session, "aaa", ContainerVerb::Stop);
        assert!(actions(&fake.runner).is_empty());
    }
    let mut different = seen.clone();
    different.sort();
    different.dedup();
    assert_eq!(different.len(), seen.len(), "{seen:?}");
    for text in &seen {
        assert!(text.contains("Docker"), "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_server_that_is_not_linux_is_asked_once() {
    let mut t = test_engine();
    let runner = FakeRunner::new();
    runner.respond_with(|input| {
        let token = token_of(input);
        success(format!("@@{token}:os\nDarwin\n@@{token}:end\n"))
    });
    let session = connect(&mut t, runner.clone());
    start(&mut t, session);
    assert!(unavailable(next_state(&mut t).await).contains("Darwin"));
    refresh(&mut t, session);
    assert!(unavailable(next_state(&mut t).await).contains("Darwin"));
    assert_eq!(runner.calls(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_connection_without_a_command_channel_says_containers_are_unavailable() {
    let mut t = test_engine();
    let session = t.add_session_with("prod", Arc::new(FakeFs::new()));
    start(&mut t, session);
    assert!(unavailable(next_state(&mut t).await).contains("can't run commands"));
}

#[tokio::test(start_paused = true)]
async fn a_hung_docker_fails_after_the_timeout_and_a_refresh_can_try_again() {
    let mut t = test_engine();
    let stalled = Arc::new(Stalled(AtomicUsize::new(0)));
    let session = connect(&mut t, stalled.clone());
    let started = tokio::time::Instant::now();
    start(&mut t, session);
    for _ in 0..20 {
        refresh(&mut t, session);
    }
    assert!(matches!(next_state(&mut t).await, ContainersState::Failing(_)));
    assert_eq!(started.elapsed(), POLL_TIMEOUT);
    assert_eq!(stalled.0.load(Ordering::SeqCst), 1);
    refresh(&mut t, session);
    assert!(matches!(next_state(&mut t).await, ContainersState::Failing(_)));
    assert_eq!(stalled.0.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn stopping_or_disconnecting_forgets_the_list() {
    let (mut t, fake, session) = with_snapshot("direct", |_| success(String::new())).await;
    t.engine.handle_command(Command::StopContainers { session });
    refresh(&mut t, session);
    act(&mut t, session, "aaa", ContainerVerb::Stop);
    assert_eq!(fake.listings.load(Ordering::SeqCst), 1);
    assert!(actions(&fake.runner).is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_action_runs_only_on_a_listed_container_in_an_allowed_state() {
    let (mut t, fake, session) = with_snapshot("direct", |_| success(String::new())).await;
    act(&mut t, session, "zzz", ContainerVerb::Stop);
    assert_eq!(next_notice(&mut t).await.0, Severity::Warning);
    act(&mut t, session, "aaa", ContainerVerb::Start);
    assert_eq!(next_notice(&mut t).await.0, Severity::Warning);
    act(&mut t, session, "aaa", ContainerVerb::Remove);
    assert_eq!(next_notice(&mut t).await.0, Severity::Warning);
    assert!(actions(&fake.runner).is_empty());
    act(&mut t, session, "bbb", ContainerVerb::Remove);
    let (severity, text) = next_notice(&mut t).await;
    assert_eq!((severity, text.as_str()), (Severity::Info, "Removed job"));
    assert_eq!(actions(&fake.runner), [change_script("docker rm bbb </dev/null")]);
    next_state(&mut t).await;
    assert_eq!(fake.listings.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn an_action_uses_sudo_when_the_list_needed_it() {
    let (mut t, fake, session) = with_snapshot("sudo", |_| success(String::new())).await;
    act(&mut t, session, "aaa", ContainerVerb::Restart);
    assert_eq!(next_notice(&mut t).await.1, "Restarted web");
    assert_eq!(actions(&fake.runner), [change_script("sudo -n docker restart aaa </dev/null")]);
}

#[tokio::test(start_paused = true)]
async fn an_action_slower_than_ten_seconds_still_reports_success() {
    let mut t = test_engine();
    let session = connect(&mut t, Arc::new(SlowAction(Duration::from_secs(45))));
    start(&mut t, session);
    next_state(&mut t).await;
    act(&mut t, session, "aaa", ContainerVerb::Stop);
    assert_eq!(next_notice(&mut t).await, (Severity::Info, "Stopped web".to_string()));
}

#[tokio::test(start_paused = true)]
async fn an_action_that_takes_over_a_minute_is_reported_as_unanswered() {
    let mut t = test_engine();
    let session = connect(&mut t, Arc::new(SlowAction(Duration::from_secs(90))));
    start(&mut t, session);
    next_state(&mut t).await;
    act(&mut t, session, "aaa", ContainerVerb::Stop);
    let (severity, text) = next_notice(&mut t).await;
    assert_eq!(severity, Severity::Error);
    assert!(text.contains("web") && text.contains("answer"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_failed_action_shows_dockers_message_and_refetches() {
    let (mut t, fake, session) =
        with_snapshot("direct", |_| exit(1, "Error response from daemon: No such container: aaa\n")).await;
    act(&mut t, session, "aaa", ContainerVerb::Stop);
    let (severity, text) = next_notice(&mut t).await;
    assert_eq!(severity, Severity::Error);
    assert!(text.contains("web") && text.contains("No such container"), "{text}");
    next_state(&mut t).await;
    assert_eq!(fake.listings.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn sudo_failures_name_the_container_and_the_reason() {
    for (stderr, wanted) in [
        ("sudo: a password is required", "password"),
        ("me is not in the sudoers file.", "isn't allowed"),
        ("sh: 1: sudo: not found", "isn't installed"),
    ] {
        let (mut t, _fake, session) = with_snapshot("sudo", move |_| exit(1, stderr)).await;
        act(&mut t, session, "aaa", ContainerVerb::Stop);
        let (_, text) = next_notice(&mut t).await;
        assert!(text.contains("web") && text.contains(wanted), "{text}");
    }
}

fn inspect_answer(input: &str) -> Result<CommandOutput, ProtocolError> {
    assert!(is_inspect(input));
    let t = token_of(input);
    success(format!("@@{t}:os\nLinux\n@@{t}:inspect\nimage\t\"nginx\"\nstate\t\"running\"\n@@{t}:end\n"))
}

async fn next_details(
    t: &mut TestEngine,
) -> (ContainerRef, Result<Box<porthmos_monitor::ContainerDetails>, crate::Message>) {
    next_event(t, |event| match event {
        Event::ContainerDetails { container, details, .. } => Some((container, details)),
        _ => None,
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn details_are_read_only_for_listed_containers() {
    let (mut t, fake, session) = with_snapshot("sudo", inspect_answer).await;
    details(&mut t, session, "zzz");
    assert_eq!(next_notice(&mut t).await.0, Severity::Warning);
    assert!(actions(&fake.runner).is_empty());
    details(&mut t, session, "aaa");
    let (container, found) = next_details(&mut t).await;
    assert_eq!(container, reference("aaa"));
    let found = found.expect("details");
    assert_eq!((found.image.as_str(), found.state), ("nginx", ContainerState::Running));
    assert!(actions(&fake.runner)[0].contains("sudo -n docker inspect"));
}

#[tokio::test(start_paused = true)]
async fn details_that_cannot_be_read_say_so() {
    let (mut t, _fake, session) = with_snapshot("direct", |_| success(String::new())).await;
    details(&mut t, session, "aaa");
    let (_, found) = next_details(&mut t).await;
    assert!(found.expect_err("no details").to_string().contains("web"));
}

#[tokio::test(start_paused = true)]
async fn a_container_gone_from_the_server_is_said_and_the_list_fetched_again() {
    let (mut t, fake, session) = with_snapshot("direct", |input| {
        let t = token_of(input);
        success(format!("@@{t}:os\nLinux\n@@{t}:inspect\nError: No such container: aaa\n@@{t}:end\n"))
    })
    .await;
    details(&mut t, session, "aaa");
    let (severity, text) = next_notice(&mut t).await;
    assert_eq!(severity, Severity::Warning);
    assert!(text.contains("web") && text.contains("no longer on the server"), "{text}");
    assert!(matches!(next_state(&mut t).await, ContainersState::Snapshot(_)));
    assert_eq!(fake.listings.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn unanswered_detail_requests_do_not_pile_up_and_only_the_latest_waits() {
    let mut t = test_engine();
    let runner = Arc::new(StalledInspect(AtomicUsize::new(0)));
    let session = connect(&mut t, runner.clone());
    start(&mut t, session);
    assert!(matches!(next_state(&mut t).await, ContainersState::Snapshot(_)));

    for name in ["aaa", "bbb", "aaa", "bbb"] {
        details(&mut t, session, name);
    }
    let (first, found) = next_details(&mut t).await;
    assert_eq!(first, reference("aaa"));
    assert!(found.expect_err("timed out").to_string().contains("didn't answer in time"));
    let (second, _) = next_details(&mut t).await;
    assert_eq!(second, reference("bbb"));
    assert_eq!(runner.0.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn a_container_log_reports_a_missing_docker() {
    let (mut t, fake, session) = with_snapshot("direct", |_| success(String::new())).await;
    let runner = fake.runner;
    runner.push_stream(ScriptedStream {
        chunks: Vec::new(),
        delay: None,
        end: StreamEnd { status: Some(127), stderr: Vec::new() },
    });
    let source = LogSource::Container { container: reference("aaa"), privilege: Privilege::Direct };
    t.engine.handle_command(Command::StartLog { id: 1, session, source, initial_lines: 100 });
    let message = next_event(&mut t, |event| match event {
        Event::Log { state: LogState::Unavailable(message), .. } => Some(message.to_string()),
        _ => None,
    })
    .await;
    assert!(message.contains("Docker"), "{message}");
    assert!(runner.commands().iter().any(|command| command.contains("exec docker logs -f --tail 100 aaa")));
}

#[tokio::test(start_paused = true)]
async fn logs_are_followed_only_for_a_container_that_was_listed() {
    let (mut t, fake, session) = with_snapshot("direct", |_| success(String::new())).await;
    t.engine.handle_command(Command::StopContainers { session });
    let follow = |t: &mut TestEngine, id, name| {
        let source = LogSource::Container { container: reference(name), privilege: Privilege::Direct };
        t.engine.handle_command(Command::StartLog { id, session, source, initial_lines: 100 });
    };

    follow(&mut t, 1, "zzz");
    let refused = next_event(&mut t, |event| match event {
        Event::Log { id: 1, state: LogState::Unavailable(message) } => Some(message.to_string()),
        _ => None,
    })
    .await;
    assert!(refused.contains("no longer in the list"), "{refused}");
    assert!(!fake.runner.commands().iter().any(|command| command.contains("zzz")));

    follow(&mut t, 2, "aaa");
    sleep(Duration::from_secs(1)).await;
    assert!(fake.runner.commands().iter().any(|command| command.contains("docker logs -f --tail 100 aaa")));
}

#[tokio::test(start_paused = true)]
async fn stats_are_read_once_at_a_time_and_reach_the_panel() {
    let (mut t, _, session) = with_snapshot("direct", |_| success("aaa\t1.5%\t2MiB / 4MiB\t50%\n".to_string())).await;

    t.engine.handle_command(Command::ContainerStats { session });
    t.engine.handle_command(Command::ContainerStats { session });
    let stats = next_event(&mut t, |event| match event {
        Event::ContainerStats { stats, .. } => Some(stats),
        _ => None,
    })
    .await;

    assert_eq!(stats.len(), 1);
    assert_eq!((stats[0].cpu.as_str(), stats[0].memory.as_str()), ("1.5%", "2MiB"));
    assert!(!t.drain().iter().any(|event| matches!(event, Event::ContainerStats { .. })));
}

async fn open_files(t: &mut TestEngine, session: SessionId) -> SessionId {
    t.engine.handle_command(Command::OpenContainerFiles { session, container: reference("aaa") });
    next_event(t, |event| match event {
        Event::ContainerFilesOpened { session } => Some(session),
        _ => None,
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn a_containers_files_open_once_as_their_own_tab_and_close_with_the_server() {
    let (mut t, _, session) = with_snapshot("direct", |_| success(String::new())).await;

    let child = open_files(&mut t, session).await;
    assert_eq!(open_files(&mut t, session).await, child);

    assert_ne!(child, session);
    assert_eq!(t.engine.book.sessions[&child].name, "web @ prod");
    assert!(t.engine.book.sessions[&child].fs.runner().is_none());
    assert!(t.engine.shell_target(child).is_none(), "a terminal here would open on the server itself");
    t.engine.remember_open_connections();
    assert!(!t.engine.ui_state.reopen.contains(&"web @ prod".to_string()));

    t.engine.handle_command(Command::Disconnect { session });
    assert!(t.engine.book.sessions.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_stopped_container_has_no_files_to_open() {
    let (mut t, _, session) = with_snapshot("direct", |_| success(String::new())).await;

    t.engine.handle_command(Command::OpenContainerFiles { session, container: reference("bbb") });

    assert_eq!(next_notice(&mut t).await.0, Severity::Warning);
    assert_eq!(t.engine.book.sessions.len(), 1);
}

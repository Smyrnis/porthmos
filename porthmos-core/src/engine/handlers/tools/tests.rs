use std::{collections::BTreeMap, sync::Arc, time::Duration};

use porthmos_audit::{Actor, Outcome, Record, Verdict, verify};
use porthmos_vfs::{
    CommandOutput, CommandRunner, ProtocolError, async_trait,
    testing::{FakeFs, FakeRunner},
};

use super::*;
use crate::{
    config::settings::RedactionSettings,
    engine::{
        Command, Event, RunId, ToolActor,
        testing::{TestEngine, test_engine},
    },
    i18n,
    profiles::{ConnectionProfile, store},
};

const FILE_TEXT: &str = "line one of the notes\n";
const FILE_PATH: &str = "/srv/app/notes.txt";

fn github_token() -> String {
    ["gh", "p_", &"q".repeat(36)].concat()
}

fn agent() -> ToolActor {
    ToolActor::Agent("diagnostics".to_string())
}

fn reading(path: &str) -> String {
    format!(r#"{{"path":"{path}"}}"#)
}

fn answering_reads(content: String) -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.respond_with(move |command| {
        let stdout = if command.starts_with("p=") { format!("{FILE_PATH}\n") } else { content.clone() };
        Ok(CommandOutput { stdout: stdout.into_bytes(), stderr: Vec::new(), status: Some(0) })
    });
    runner
}

struct Forbidden;

#[async_trait]
impl CommandRunner for Forbidden {
    async fn run_with_input(&self, _command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        panic!("the runner must not be called");
    }
}

fn connect_labelled(t: &mut TestEngine, name: &str, environment: Option<&str>, runner: Arc<dyn CommandRunner>) -> u64 {
    seed(t, name, environment);
    t.add_session_with(name, Arc::new(FakeFs::new().with_runner(runner)))
}

fn connect(t: &mut TestEngine, name: &str, runner: Arc<dyn CommandRunner>) -> u64 {
    connect_labelled(t, name, None, runner)
}

fn run(t: &mut TestEngine, call: RunId, actor: ToolActor, connection: &str, tool: &str, arguments: &str) {
    t.engine.handle_command(Command::RunTool {
        call,
        actor,
        connection: connection.to_string(),
        tool: tool.to_string(),
        arguments: ToolArguments::new(arguments.to_string()),
    });
}

async fn finished(t: &mut TestEngine, call: RunId) -> Result<ToolReply, Message> {
    t.run_internal().await;
    let events = t.drain();
    let mut found = None;
    for event in events {
        if let Event::ToolFinished { call: id, outcome } = event {
            assert_eq!(id, call);
            found = Some(outcome);
        }
    }
    found.expect("a ToolFinished event")
}

fn denial(key: &str) -> Message {
    Message::new(i18n::text(key))
}

fn records(t: &TestEngine) -> Vec<Record> {
    let text = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap_or_default();
    text.lines().map(|line| serde_json::from_str(line).expect("an audit record")).collect()
}

fn outcomes(t: &TestEngine) -> Vec<Outcome> {
    records(t).iter().map(|record| record.outcome).collect()
}

fn seed(t: &TestEngine, name: &str, environment: Option<&str>) {
    store::save(
        &t.engine.host.paths,
        &ConnectionProfile {
            environment: environment.map(str::to_string),
            local_model_only: false,
            name: name.to_string(),
            protocol: "sftp".to_string(),
            host: "h".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();
}

#[tokio::test]
async fn run_tool_for_an_agent_returns_a_redacted_result_and_writes_two_audit_records() {
    let mut t = test_engine();
    t.engine.open_audit();
    let token = github_token();
    let runner = answering_reads(format!("{FILE_TEXT}token {token}\n"));
    connect(&mut t, "box", runner);

    run(&mut t, 7, agent(), "box", "read_file", &reading(FILE_PATH));
    t.run_internal().await;
    let events = t.drain();

    let reply = events
        .iter()
        .find_map(|event| match event {
            Event::ToolFinished { call: 7, outcome: Ok(reply) } => Some(reply.clone()),
            _ => None,
        })
        .expect("a successful ToolFinished");
    assert!(reply.text.contains("line one of the notes"));
    assert!(!reply.text.contains(&token));
    assert_eq!(reply.redactions, 1);
    assert!(!reply.truncated);
    let others: Vec<String> = events
        .iter()
        .filter(|event| !matches!(event, Event::ToolFinished { .. }))
        .map(|event| format!("{event:?}"))
        .collect();
    assert!(others.iter().all(|shown| !shown.contains("line one")), "{others:?}");
    let audit = t.engine.host.paths.audit_file();
    assert_eq!(verify(&audit).unwrap(), Verdict::Intact { records: 2 });
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Ok]);
    let written = records(&t);
    assert!(written.iter().all(|record| record.actor == Actor::Agent("diagnostics".to_string())));
    assert!(written.iter().all(|record| record.connection == "box"));
    let bytes = String::from_utf8(std::fs::read(&audit).unwrap()).unwrap();
    for hidden in ["line one", &token] {
        assert!(!bytes.contains(hidden), "the audit log holds {hidden}");
    }
}

#[tokio::test]
async fn run_tool_on_a_connection_that_is_not_connected_answers_not_connected() {
    let mut t = test_engine();
    t.engine.open_audit();

    run(&mut t, 1, agent(), "ghost", "read_file", &reading(FILE_PATH));
    let events = t.drain();

    let message = Message::new(i18n::text_with("tool.not_connected", &[("name", "ghost")]));
    assert!(
        matches!(events.as_slice(), [Event::ToolFinished { call: 1, outcome: Err(found) }] if *found == message),
        "{events:?}"
    );
}

#[tokio::test]
async fn run_tool_on_a_prod_connection_is_declined_and_runs_nothing() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect_labelled(&mut t, "live", Some("prod"), Arc::new(Forbidden));

    run(&mut t, 2, agent(), "live", "read_file", &reading(FILE_PATH));
    let outcome = finished(&mut t, 2).await;

    assert_eq!(outcome, Err(denial("tool.declined")));
    assert_eq!(verify(&t.engine.host.paths.audit_file()).unwrap(), Verdict::Intact { records: 2 });
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Declined]);
    assert_eq!(records(&t)[0].environment, "prod");
}

#[tokio::test]
async fn run_tool_when_the_audit_log_could_not_be_opened_fails_closed_with_audit_unavailable() {
    let mut t = test_engine();
    std::fs::create_dir_all(t.engine.host.paths.audit_file()).unwrap();
    t.engine.open_audit();
    assert!(t.engine.audit.is_none());
    let runner = answering_reads(FILE_TEXT.to_string());
    connect(&mut t, "box", runner.clone());
    t.drain();

    run(&mut t, 3, agent(), "box", "read_file", &reading(FILE_PATH));
    let outcome = finished(&mut t, 3).await;

    assert_eq!(outcome, Err(denial("audit.unavailable")));
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn agent_with_run_command_is_denied() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));

    run(&mut t, 4, agent(), "box", "run_command", r#"{"command":"rm -rf /"}"#);
    let outcome = finished(&mut t, 4).await;

    assert_eq!(outcome, Err(denial("tool.denied.risk_not_permitted")));
    assert_eq!(outcomes(&t), [Outcome::Denied]);
    let bytes = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap();
    assert!(bytes.contains("rm -rf /"), "a refused command is still recorded");
}

#[tokio::test]
async fn user_with_run_command_runs_and_is_audited_as_the_user() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = FakeRunner::new();
    runner.respond_with(|_| Ok(CommandOutput { stdout: b"hello\n".to_vec(), stderr: Vec::new(), status: Some(0) }));
    connect(&mut t, "box", runner.clone());

    run(&mut t, 5, ToolActor::User, "box", "run_command", r#"{"command":"echo hello"}"#);
    let outcome = finished(&mut t, 5).await;

    let reply = outcome.expect("the command ran");
    assert_eq!(reply.text, "hello\n");
    assert_eq!(runner.commands(), ["echo hello"]);
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Ok]);
    assert!(records(&t).iter().all(|record| record.actor == porthmos_audit::Actor::User));
}

#[tokio::test]
async fn cancel_tool_ends_a_running_call_as_cancelled() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = answering_reads(FILE_TEXT.to_string());
    runner.hang();
    connect(&mut t, "box", runner.clone());

    run(&mut t, 6, agent(), "box", "read_file", &reading(FILE_PATH));
    for _ in 0..200 {
        if runner.calls() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(runner.calls(), 1);
    t.engine.handle_command(Command::CancelTool { call: 6 });
    let outcome = finished(&mut t, 6).await;

    assert_eq!(outcome, Err(denial("tool.cancelled")));
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Cancelled]);
    assert_eq!(verify(&t.engine.host.paths.audit_file()).unwrap(), Verdict::Intact { records: 2 });
}

#[tokio::test]
async fn disconnecting_while_a_call_runs_ends_it_once_and_audits_it_as_cancelled() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = answering_reads(FILE_TEXT.to_string());
    runner.hang();
    let session = connect(&mut t, "box", runner.clone());

    run(&mut t, 8, agent(), "box", "read_file", &reading(FILE_PATH));
    for _ in 0..200 {
        if runner.calls() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    t.drain();
    t.engine.handle_command(Command::Disconnect { session });
    let events = t.drain();
    t.settle().await;
    let later = t.drain();

    let ended: Vec<_> = events
        .iter()
        .chain(later.iter())
        .filter(|event| matches!(event, Event::ToolFinished { call: 8, .. }))
        .collect();
    assert!(
        matches!(ended.as_slice(), [Event::ToolFinished { outcome: Err(found), .. }]
            if *found == denial("common.session_disconnected")),
        "{ended:?}"
    );
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Cancelled]);
}

#[tokio::test]
async fn list_tools_for_an_agent_has_no_run_command() {
    let mut t = test_engine();

    t.engine.handle_command(Command::ListTools { actor: agent() });
    t.engine.handle_command(Command::ListTools { actor: ToolActor::User });
    let mut lists = t.drain().into_iter().filter_map(|event| match event {
        Event::Tools(listing) => Some(listing),
        _ => None,
    });

    let for_agent = lists.next().expect("the agent's tools");
    let for_user = lists.next().expect("the owner's tools");
    let names = |listing: &[ToolListing]| listing.iter().map(|tool| tool.name.clone()).collect::<Vec<_>>();
    assert!(names(&for_agent).contains(&"read_file".to_string()));
    assert!(!names(&for_agent).contains(&"run_command".to_string()));
    assert!(names(&for_user).contains(&"run_command".to_string()));
    assert!(for_agent.iter().all(|tool| !tool.description.is_empty() && tool.schema.starts_with('{')));
}

#[tokio::test]
async fn path_rules_for_includes_host_rules_in_the_broker_call() {
    let mut t = test_engine();
    t.engine.open_audit();
    t.engine.redaction = RedactionSettings {
        never_send_paths: Vec::new(),
        hosts: BTreeMap::from([("box".to_string(), vec!["/srv/app/**".to_string()])]),
    };
    let runner = answering_reads(FILE_TEXT.to_string());
    connect(&mut t, "box", runner.clone());

    run(&mut t, 9, agent(), "box", "read_file", &reading(FILE_PATH));
    let outcome = finished(&mut t, 9).await;

    assert_eq!(outcome, Err(denial("tool.withheld")));
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn arguments_that_are_not_json_answer_bad_arguments_without_echoing_them() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = answering_reads(FILE_TEXT.to_string());
    connect(&mut t, "box", runner.clone());

    run(&mut t, 10, agent(), "box", "read_file", "{SECRETVALUE not json");
    let outcome = finished(&mut t, 10).await;

    let expected = Message::new(i18n::text_with("tool.bad_arguments", &[("field", "arguments")]));
    assert_eq!(outcome, Err(expected));
    assert_eq!(runner.calls(), 0);
    assert_eq!(outcomes(&t), [Outcome::Denied]);
    let bytes = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap();
    assert!(!bytes.contains("SECRETVALUE"));
}

#[tokio::test]
async fn a_bad_argument_names_its_field_and_never_its_value() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));

    run(&mut t, 11, agent(), "box", "read_file", r#"{"path":"/a","bogus":"SECRETVALUE"}"#);
    let outcome = finished(&mut t, 11).await;

    let expected = Message::new(i18n::text_with("tool.bad_arguments", &[("field", "bogus")]));
    assert_eq!(outcome, Err(expected));
    let bytes = std::fs::read_to_string(t.engine.host.paths.audit_file()).unwrap();
    assert!(!bytes.contains("SECRETVALUE"));
}

#[tokio::test]
async fn an_unknown_tool_answers_unknown_tool() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));

    run(&mut t, 12, agent(), "box", "nope", "{}");

    assert_eq!(finished(&mut t, 12).await, Err(denial("tool.unknown")));
}

#[tokio::test]
async fn a_connection_that_cannot_run_commands_answers_unsupported() {
    let mut t = test_engine();
    t.engine.open_audit();
    seed(&t, "files", None);
    t.add_session_with("files", Arc::new(FakeFs::new()));

    run(&mut t, 13, agent(), "files", "read_file", &reading(FILE_PATH));

    assert_eq!(finished(&mut t, 13).await, Err(denial("tool.unsupported")));
    assert_eq!(outcomes(&t), [Outcome::Denied]);
}

#[test]
fn every_broker_error_maps_to_its_own_text_and_the_failure_reason_only() {
    use porthmos_broker::{ArgumentError, BrokerError, DenyReason};

    let errors = [
        BrokerError::UnknownTool,
        BrokerError::BadArguments(ArgumentError::NotAnObject),
        BrokerError::Denied(DenyReason::ToolDenied),
        BrokerError::Denied(DenyReason::ToolNotAllowed),
        BrokerError::Denied(DenyReason::ConnectionDenied),
        BrokerError::Denied(DenyReason::RiskNotPermitted),
        BrokerError::Unsupported,
        BrokerError::Declined,
        BrokerError::AuditUnavailable,
        BrokerError::AuditWriteFailed,
        BrokerError::TimedOut,
        BrokerError::Cancelled,
        BrokerError::Withheld,
        BrokerError::Failed("the command timed out".to_string()),
    ];

    let texts: Vec<String> = errors.iter().map(|error| failure(error.clone()).to_string()).collect();

    for (index, text) in texts.iter().enumerate() {
        assert!(!text.starts_with("tool.") && !text.starts_with("audit."), "{text}");
        assert!(!text.contains("%{"), "{text}");
        assert!(!texts[..index].contains(text), "{text} repeats");
    }
    assert!(texts[13].contains("the command timed out"));
}

async fn declined_on(t: &mut TestEngine, call: RunId) {
    run(t, call, agent(), "box", "read_file", &reading(FILE_PATH));
    assert_eq!(finished(t, call).await, Err(denial("tool.declined")));
    assert_eq!(outcomes(t), [Outcome::Requested, Outcome::Declined]);
    assert_eq!(records(t)[0].environment, "prod");
}

#[tokio::test]
async fn a_corrupt_profile_store_fails_closed_to_prod_and_runs_nothing() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));
    std::fs::write(t.engine.host.paths.connections_file(), "this is [not toml").unwrap();
    assert!(t.engine.all_profiles().is_err());

    declined_on(&mut t, 20).await;
}

#[tokio::test]
async fn a_connection_deleted_after_connecting_fails_closed_to_prod() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));
    store::delete(&t.engine.host.paths, "box").unwrap();

    declined_on(&mut t, 21).await;
}

#[tokio::test]
async fn a_connection_renamed_after_connecting_fails_closed_to_prod() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));
    store::delete(&t.engine.host.paths, "box").unwrap();
    seed(&t, "renamed", None);

    declined_on(&mut t, 22).await;
}

#[tokio::test]
async fn an_unlabelled_profile_stays_non_prod_and_runs_without_consent() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", answering_reads(FILE_TEXT.to_string()));

    run(&mut t, 23, agent(), "box", "read_file", &reading(FILE_PATH));

    assert!(finished(&mut t, 23).await.is_ok());
    assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Ok]);
    assert!(records(&t).iter().all(|record| record.environment.is_empty()));
}

#[tokio::test]
async fn dev_and_staging_profiles_run_without_consent_and_are_audited_with_their_tier() {
    for (label, shown) in [("dev", "dev"), ("staging", "staging"), ("production", "prod")] {
        let mut t = test_engine();
        t.engine.open_audit();
        connect_labelled(&mut t, "box", Some(label), answering_reads(FILE_TEXT.to_string()));

        run(&mut t, 24, agent(), "box", "read_file", &reading(FILE_PATH));
        let outcome = finished(&mut t, 24).await;

        let written = records(&t);
        assert!(written.iter().all(|record| record.environment == shown), "{shown}");
        if shown == "prod" {
            assert_eq!(outcome, Err(denial("tool.declined")));
        } else {
            assert!(outcome.is_ok(), "{shown}");
            assert_eq!(outcomes(&t), [Outcome::Requested, Outcome::Ok]);
        }
    }
}

#[tokio::test]
async fn a_panicking_call_ends_with_one_error_frees_its_id_and_can_be_retried() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect(&mut t, "box", Arc::new(Forbidden));

    run(&mut t, 30, agent(), "box", "read_file", &reading(FILE_PATH));
    t.settle().await;
    let events = t.drain();

    let ended: Vec<_> = events.iter().filter(|event| matches!(event, Event::ToolFinished { .. })).collect();
    assert!(
        matches!(ended.as_slice(), [Event::ToolFinished { call: 30, outcome: Err(found) }]
            if *found == denial("tool.stopped")),
        "{events:?}"
    );
    assert!(t.engine.tool_run.live.is_empty());
    run(&mut t, 30, agent(), "box", "nope", "{}");
    assert_eq!(finished(&mut t, 30).await, Err(denial("tool.unknown")));
}

#[tokio::test]
async fn a_second_call_with_a_live_id_is_refused_with_an_error_and_the_first_keeps_running() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = answering_reads(FILE_TEXT.to_string());
    runner.hang();
    connect(&mut t, "box", runner.clone());
    run(&mut t, 40, agent(), "box", "read_file", &reading(FILE_PATH));

    run(&mut t, 40, agent(), "box", "read_file", &reading(FILE_PATH));
    let events = t.drain();

    assert!(
        matches!(events.as_slice(), [Event::ToolFinished { call: 40, outcome: Err(found) }]
            if *found == denial("tool.busy")),
        "{events:?}"
    );
    assert!(t.engine.tool_run.live.contains_key(&40));
    t.engine.handle_command(Command::CancelTool { call: 40 });
    assert_eq!(finished(&mut t, 40).await, Err(denial("tool.cancelled")));
}

async fn wait_for_calls(runner: &FakeRunner, calls: usize) {
    for _ in 0..200 {
        if runner.calls() == calls {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(runner.calls(), calls);
}

#[test]
fn a_set_environment_label_that_cannot_be_read_counts_as_prod() {
    let cases = [
        (Some("prd"), Some(Tier::Prod)),
        (Some("prodution"), Some(Tier::Prod)),
        (Some("qa-eu"), Some(Tier::Prod)),
        (Some(""), None),
        (Some("   "), None),
        (None, None),
        (Some("staging"), Some(Tier::Staging)),
        (Some(" Production "), Some(Tier::Prod)),
        (Some("dev"), Some(Tier::Dev)),
    ];
    for (label, expected) in cases {
        let t = test_engine();
        seed(&t, "box", label);

        assert_eq!(t.engine.tool_tier("box"), expected, "{label:?}");
    }
}

#[tokio::test]
async fn a_misspelt_prod_label_asks_for_consent_and_runs_nothing() {
    let mut t = test_engine();
    t.engine.open_audit();
    connect_labelled(&mut t, "box", Some("prd"), Arc::new(Forbidden));

    declined_on(&mut t, 50).await;
}

#[test]
fn the_debug_output_of_a_run_tool_command_never_shows_its_arguments() {
    let secret = ["hunter", "2-", "tool-secret"].concat();
    let command = Command::RunTool {
        call: 1,
        actor: agent(),
        connection: "box".to_string(),
        tool: "read_file".to_string(),
        arguments: ToolArguments::new(format!(r#"{{"path":"/srv/{secret}"}}"#)),
    };

    let shown = format!("{command:?}");

    assert!(!shown.contains(&secret), "{shown}");
    assert!(!shown.contains("/srv"), "{shown}");
    assert!(shown.contains("read_file"), "{shown}");
}

#[tokio::test]
async fn a_late_result_from_a_disconnected_call_never_answers_a_new_call_with_the_same_id() {
    let mut t = test_engine();
    t.engine.open_audit();
    let first = answering_reads(FILE_TEXT.to_string());
    first.hang();
    let session = connect(&mut t, "box", first.clone());
    run(&mut t, 60, agent(), "box", "read_file", &reading(FILE_PATH));
    wait_for_calls(&first, 1).await;

    t.engine.handle_command(Command::Disconnect { session });
    let late = tokio::time::timeout(Duration::from_secs(2), t.internal.recv())
        .await
        .expect("the old call reports within two seconds")
        .expect("the internal channel is open");
    assert!(matches!(late, Internal::ToolFinished { call: 60, .. }));
    t.drain();
    t.add_session_with("box", Arc::new(FakeFs::new().with_runner(answering_reads(FILE_TEXT.to_string()))));
    run(&mut t, 60, agent(), "box", "read_file", &reading(FILE_PATH));
    t.engine.handle_internal(late);

    assert!(t.drain().is_empty());
    assert!(t.engine.tool_run.live.contains_key(&60));
    let reply = finished(&mut t, 60).await.expect("the new call's own result");
    assert_eq!(reply.text, FILE_TEXT);
    assert!(t.engine.tool_run.live.is_empty());
}

#[tokio::test]
async fn aborting_a_running_call_ends_it_once_as_stopped_and_frees_its_id() {
    let mut t = test_engine();
    t.engine.open_audit();
    let runner = answering_reads(FILE_TEXT.to_string());
    runner.hang();
    connect(&mut t, "box", runner.clone());
    run(&mut t, 70, agent(), "box", "read_file", &reading(FILE_PATH));
    wait_for_calls(&runner, 1).await;
    t.drain();

    t.engine.tasks.abort_all();
    t.settle().await;
    let events = t.drain();

    let ended: Vec<_> = events.iter().filter(|event| matches!(event, Event::ToolFinished { .. })).collect();
    assert!(
        matches!(ended.as_slice(), [Event::ToolFinished { call: 70, outcome: Err(found) }]
            if *found == denial("tool.stopped")),
        "{events:?}"
    );
    assert!(t.engine.tool_run.live.is_empty());
}

fn seed_flagged(t: &TestEngine, name: &str, local_model_only: bool) {
    store::save(
        &t.engine.host.paths,
        &ConnectionProfile {
            local_model_only,
            environment: None,
            name: name.to_string(),
            protocol: "sftp".to_string(),
            host: "h".to_string(),
            port: Some(22),
            username: "deploy".to_string(),
            options: BTreeMap::new(),
            group: None,
            tags: Vec::new(),
            in_keyring: Vec::new(),
            color: None,
            policy: Default::default(),
        },
    )
    .unwrap();
}

#[test]
fn local_model_only_is_true_for_an_unreadable_store() {
    let t = test_engine();
    std::fs::create_dir_all(&t.engine.host.paths.config_dir).unwrap();
    std::fs::write(t.engine.host.paths.connections_file(), "[connections.box\nnot toml").unwrap();

    assert!(t.engine.local_model_only("box"));
}

#[test]
fn local_model_only_is_true_for_an_unknown_name() {
    let t = test_engine();
    seed_flagged(&t, "box", false);

    assert!(t.engine.local_model_only("elsewhere"));
}

#[test]
fn local_model_only_is_true_for_orphan_labels() {
    let t = test_engine();
    store::save_ssh_labels(
        &t.engine.host.paths,
        "gone",
        &crate::profiles::Labels { group: Some("A".into()), ..Default::default() },
    )
    .unwrap();

    assert!(t.engine.local_model_only("gone"));
}

#[test]
fn local_model_only_is_false_for_a_plain_profile() {
    let t = test_engine();
    seed_flagged(&t, "box", false);

    assert!(!t.engine.local_model_only("box"));
}

#[test]
fn local_model_only_is_true_when_set_on_a_profile() {
    let t = test_engine();
    seed_flagged(&t, "box", true);

    assert!(t.engine.local_model_only("box"));
}

#[test]
fn local_model_only_is_true_when_set_on_labels_of_an_ssh_host() {
    let mut t = test_engine();
    let protocol = porthmos_vfs::testing::FakeProtocol::new(FakeFs::new()).with_id("sftp").with_discovered(vec![
        porthmos_vfs::Target {
            name: "web1".into(),
            host: "h".into(),
            port: 22,
            username: "u".into(),
            password: None,
            options: BTreeMap::new(),
        },
    ]);
    t.engine.host.protocols = vec![Arc::new(protocol)];
    assert!(!t.engine.local_model_only("web1"));

    store::save_ssh_labels(
        &t.engine.host.paths,
        "web1",
        &crate::profiles::Labels { local_model_only: true, ..Default::default() },
    )
    .unwrap();

    assert!(t.engine.local_model_only("web1"));
}

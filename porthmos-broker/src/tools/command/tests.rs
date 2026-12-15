use porthmos_ops::{Mode, OWNER_ROLE, Subject};
use serde_json::json;

use super::*;
use crate::registry::Registry;
use crate::tools::testing::{answering_bytes, failing, failure, run};
use porthmos_ops::Policy;

#[tokio::test]
async fn run_command_is_execute_risk_and_runs_the_text_unchanged() {
    let hostile = "echo \"$(id)\" `id`; cat 'a b' \\\n  | wc -l\n-rf";
    let runner = answering_bytes(Some(3), b"out\n", b"err\n");

    let output = run(&RunCommand, &runner, json!({"command": hostile})).await.unwrap();

    assert_eq!(RunCommand.risk(), Risk::Execute);
    assert_eq!(runner.commands(), [hostile]);
    assert_eq!(runner.shells(), [hostile]);
    assert_eq!(
        output,
        ToolOutput {
            text: "out\n".into(),
            truncated: false,
            status: Some(3),
            stderr: "err\n".into(),
            ..ToolOutput::default()
        }
    );
    assert_eq!(RunCommand.preview(&json!({"command": hostile})).unwrap(), hostile);
}

#[tokio::test]
async fn run_command_decodes_both_streams_lossily_and_reports_a_missing_status() {
    let runner = answering_bytes(None, b"a\xffb\0c", b"\xc3\x28");

    let output = run(&RunCommand, &runner, json!({"command": "true"})).await.unwrap();

    assert_eq!(output.text, "a\u{fffd}b\0c");
    assert_eq!(output.stderr, "\u{fffd}(");
    assert_eq!(output.status, None);
}

#[tokio::test]
async fn run_command_is_not_listed_for_agents() {
    let registry = Registry::standard();

    let agent = registry.describe(&Subject::agent("claude").with_roles([OWNER_ROLE]), &Policy::default(), None);
    let user = registry.describe(&Subject::user("you").with_roles([OWNER_ROLE]), &Policy::default(), Some(Mode::Allow));

    assert!(agent.iter().all(|info| info.name != "run_command"));
    assert!(user.iter().any(|info| info.name == "run_command"));
    assert!(registry.get("run_command").is_some());
    let executing: Vec<&str> = user
        .iter()
        .filter(|info| registry.get(info.name).unwrap().risk() == Risk::Execute)
        .map(|info| info.name)
        .collect();
    let changing = [
        "check_port",
        "create_tunnel",
        "execute_container_command",
        "restart_container",
        "restart_service",
        "run_command",
        "start_service",
        "stop_service",
        "transfer_file",
        "write_file",
    ];
    assert_eq!(executing, changing);
}

#[tokio::test]
async fn a_runner_error_is_a_fixed_reason() {
    let failure = failure(run(&RunCommand, &failing(), json!({"command": "true"})).await);

    assert_eq!(failure, "the command could not be run");
}

#[tokio::test]
async fn unknown_and_hostile_arguments_are_rejected_without_echoing_values() {
    let runner = answering_bytes(Some(0), b"", b"");
    let secret = ["sk", "-live-", "abc123"].concat();
    let long = "x".repeat(1_048_577);
    let cases = [
        json!({}),
        json!({"command": ""}),
        json!({"command": null}),
        json!({"command": 7}),
        json!({"command": ["ls"]}),
        json!({"command": "a\0b"}),
        json!({"command": long}),
        json!({"command": "ls", "bogus": secret}),
        json!({"command": "ls", "timeout": 5}),
        json!([secret]),
        json!(secret),
    ];

    for arguments in cases {
        let rendered = arguments.to_string();
        assert!(RunCommand.preview(&arguments).is_err(), "{rendered:.40}");
        let reason = failure(run(&RunCommand, &runner, arguments.clone()).await);
        assert_eq!(reason, "the arguments are not valid");
        let error = format!("{:?} {}", RunCommand.preview(&arguments), RunCommand.preview(&arguments).unwrap_err());
        assert!(!error.contains(&secret) && !error.contains("xxxx"), "{error:.80}");
    }
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn a_long_command_and_the_longest_allowed_command_run_unchanged() {
    let runner = answering_bytes(Some(0), b"", b"");
    let long = "x".repeat(100_000);
    let longest = "y".repeat(1_048_576);

    run(&RunCommand, &runner, json!({"command": long})).await.unwrap();
    run(&RunCommand, &runner, json!({"command": longest})).await.unwrap();

    assert_eq!(runner.commands(), ["x".repeat(100_000), "y".repeat(1_048_576)]);
}

#[test]
fn the_schema_requires_exactly_a_command() {
    let schema: serde_json::Value = serde_json::from_str(RunCommand.schema()).unwrap();

    assert_eq!(schema["required"], json!(["command"]));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["command"]["maxLength"], 1_048_576);
}

#[test]
fn the_check_and_undo_are_optional_and_never_part_of_the_command() {
    let arguments = serde_json::json!({"command": "rm /tmp/x", "verify": "ls /tmp", "undo": "touch /tmp/x"});

    assert_eq!(RunCommand.preview(&arguments).unwrap(), "rm /tmp/x");
    let follow_up = RunCommand.follow_up(&arguments);
    assert_eq!(follow_up.verify.as_deref(), Some("ls /tmp"));
    assert_eq!(follow_up.undo.as_deref(), Some("touch /tmp/x"));
    assert!(RunCommand.follow_up(&serde_json::json!({"command": "id"})).verify.is_none());
    assert!(RunCommand.preview(&serde_json::json!({"command": "id", "verify": 3})).is_err());
}

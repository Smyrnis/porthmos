use porthmos_ops::{Mode, OWNER_ROLE, Subject};
use serde_json::{Value, json};

use super::testing::{NOT_LINUX, PORTS, PROBE, SERVICES, answering, answering_bytes, failing, failure, run, token_in};
use crate::arguments::ArgumentError;
use crate::registry::Registry;
use crate::tool::{Tool, ToolError};
use porthmos_ops::{Policy, Risk};

const PATH_TOOLS: [&str; 6] =
    ["list_directory", "read_file", "read_logs", "search_logs", "compare_files", "follow_logs"];
const NAMES: [&str; 10] = [
    "inspect_network",
    "inspect_container",
    "list_containers",
    "read_container_logs",
    "get_listening_ports",
    "get_server_info",
    "get_service_status",
    "get_system_metrics",
    "list_processes",
    "list_services",
];

fn tool(name: &str) -> std::sync::Arc<dyn Tool> {
    Registry::standard().get(name).unwrap_or_else(|| panic!("{name} is registered")).clone()
}

fn sample(name: &str) -> Value {
    match name {
        "get_service_status" => json!({"unit": "nginx.service"}),
        "inspect_container" | "read_container_logs" => json!({"container": "web"}),
        _ => json!({}),
    }
}

fn listing_tools() -> impl Iterator<Item = &'static str> {
    NAMES.into_iter().filter(|name| !["get_service_status", "read_container_logs"].contains(name))
}

#[test]
fn every_standard_tool_is_read_risk_and_has_a_json_schema() {
    let registry = Registry::standard();

    let described = registry.describe(&Subject::agent("claude").with_roles([OWNER_ROLE]), &Policy::default(), None);

    let mut names: Vec<&str> = described.iter().map(|info| info.name).collect();
    names.sort_unstable();
    let mut expected: Vec<&str> = NAMES.into_iter().chain(PATH_TOOLS).chain(["inspect_tunnel"]).collect();
    expected.sort_unstable();
    assert_eq!(names, expected);
    for name in expected {
        let tool = registry.get(name).unwrap();
        assert_eq!(tool.risk(), Risk::Read, "{name}");
        assert!(!tool.description().is_empty(), "{name}");
        let schema: Value = serde_json::from_str(tool.schema()).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
    }
}

#[test]
fn standard_registers_the_read_tools_and_the_tools_that_change_things() {
    let registry = Registry::standard();

    for name in NAMES.into_iter().chain(PATH_TOOLS) {
        assert_eq!(registry.get(name).unwrap().risk(), Risk::Read, "{name}");
    }
    assert_eq!(registry.get("run_command").unwrap().risk(), Risk::Execute);
    let owner =
        registry.describe(&Subject::user("you").with_roles([OWNER_ROLE]), &Policy::default(), Some(Mode::Allow));
    assert_eq!(owner.len(), NAMES.len() + PATH_TOOLS.len() + 11);
}

#[test]
fn schemas_name_exactly_the_arguments_each_tool_accepts() {
    let properties = |name: &str| {
        let schema: Value = serde_json::from_str(tool(name).schema()).unwrap();
        let mut keys: Vec<String> = schema["properties"].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };

    assert!(properties("get_server_info").is_empty());
    assert!(properties("get_system_metrics").is_empty());
    assert_eq!(properties("list_processes"), ["limit"]);
    assert_eq!(properties("list_services"), ["filter", "status"]);
    assert_eq!(properties("get_service_status"), ["init", "unit"]);
    assert_eq!(properties("get_listening_ports"), ["filter"]);
    assert_eq!(properties("list_containers"), ["filter", "status"]);
    assert_eq!(properties("inspect_container"), ["container"]);
    assert_eq!(properties("read_container_logs"), ["container", "lines"]);
}

#[tokio::test]
async fn unknown_argument_is_rejected_by_every_tool() {
    for name in NAMES {
        let tool = tool(name);
        let runner = answering(PROBE);
        let mut arguments = sample(name);
        arguments["bogus"] = json!(1);

        assert_eq!(tool.preview(&arguments), Err(ArgumentError::Unknown("bogus".to_string())), "{name}");
        assert_eq!(failure(run(&*tool, &runner, arguments).await), "the arguments are not valid", "{name}");
        assert_eq!(tool.preview(&json!([])), Err(ArgumentError::NotAnObject), "{name}");
        assert_eq!(failure(run(&*tool, &runner, json!("text")).await), "the arguments are not valid", "{name}");
        assert_eq!(runner.calls(), 0, "{name}");
    }
}

#[tokio::test]
async fn preview_is_the_command_the_call_sends() {
    for name in NAMES {
        let tool = tool(name);
        let runner = answering(PROBE);

        let _ = run(&*tool, &runner, sample(name)).await;

        let sent = runner.commands().remove(0);
        let sent = match token_in(&sent) {
            Some(token) => sent.replace(&token, super::PREVIEW_TOKEN),
            None => sent,
        };
        assert_eq!(tool.preview(&sample(name)).unwrap(), sent, "{name}");
        assert_eq!(runner.shells(), ["sh -s"], "{name}");
    }
}

#[tokio::test]
async fn every_call_sends_a_fresh_token_and_the_marker_is_not_the_preview_one() {
    let runner = answering(PROBE);

    for _ in 0..2 {
        let _ = run(&*tool("get_server_info"), &runner, json!({})).await;
    }

    let commands = runner.commands();
    assert_ne!(token_in(&commands[0]), token_in(&commands[1]));
    assert_ne!(token_in(&commands[0]).as_deref(), Some(super::PREVIEW_TOKEN));
}

#[tokio::test]
async fn garbled_probe_output_is_a_failed_result_not_a_panic() {
    let secret = ["sk", "-live-", "abc123"].concat();
    let junk = format!("{secret}\nnot a probe at all\n@@@@:::\n");
    for name in listing_tools() {
        for stdout in [junk.as_bytes(), b"", b"\n\n\n", b"@@T:os\nLinux\n"] {
            let runner = answering_bytes(Some(0), stdout, b"");

            let reason = failure(run(&*tool(name), &runner, sample(name)).await);

            assert!(!reason.contains(&secret) && !reason.contains("not a probe"), "{name}: {reason}");
            assert!(reason.starts_with("the server") || reason.starts_with("systemd"), "{name}: {reason}");
        }
    }
}

#[tokio::test]
async fn unsupported_os_is_a_failed_result() {
    for name in listing_tools() {
        let runner = answering(NOT_LINUX);

        let reason = failure(run(&*tool(name), &runner, sample(name)).await);

        assert_eq!(reason, "the server is not running Linux", "{name}");
        assert!(!reason.contains("Darwin"));
    }
}

#[tokio::test]
async fn runner_error_is_a_failed_result() {
    for name in NAMES {
        let runner = failing();

        let reason = failure(run(&*tool(name), &runner, sample(name)).await);

        assert_eq!(reason, "the command could not be run", "{name}");
        assert!(!reason.contains("reset"), "the runner's own message stays out of the result");
    }
}

#[tokio::test]
async fn nonzero_exit_status_is_a_failed_result_without_output_text() {
    let secret = ["pass", "word=", "hunter2"].concat();
    for name in listing_tools() {
        for status in [Some(1), Some(255), None] {
            let runner = answering_bytes(status, PROBE.as_bytes(), secret.as_bytes());

            let reason = failure(run(&*tool(name), &runner, sample(name)).await);

            assert_eq!(reason, "the command exited with an error", "{name} {status:?}");
        }
    }
}

#[tokio::test]
async fn non_utf8_or_nul_output_is_withheld_by_every_listing_tool() {
    for name in listing_tools() {
        for stdout in [&b"\xff\xfe"[..], &b"Linux\0"[..], &b"\xc3\x28"[..]] {
            let runner = answering_bytes(Some(0), stdout, b"");
            assert_eq!(run(&*tool(name), &runner, sample(name)).await, Err(ToolError::Withheld), "{name}");
        }
    }
}

#[tokio::test]
async fn a_real_probe_with_one_invalid_byte_is_withheld_whole() {
    for (name, fixture) in [
        ("get_server_info", PROBE),
        ("list_processes", PROBE),
        ("list_services", SERVICES),
        ("get_listening_ports", PORTS),
    ] {
        let mut bytes = fixture.replace("@@T:", "@@00ab:").into_bytes();
        let at = bytes.len() - 12;
        bytes[at] = 0xff;
        let runner = answering_bytes(Some(0), &bytes, b"");

        assert_eq!(run(&*tool(name), &runner, sample(name)).await, Err(ToolError::Withheld), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_that_never_answers_times_out_with_a_fixed_reason() {
    for name in NAMES {
        let runner = answering(PROBE);
        runner.hang();

        let reason = failure(run(&*tool(name), &runner, sample(name)).await);

        assert_eq!(reason, "the command timed out", "{name}");
    }
}

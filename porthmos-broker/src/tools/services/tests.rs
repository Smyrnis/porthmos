use porthmos_monitor::status_command;
use porthmos_ops::{OWNER_ROLE, Subject};
use serde_json::json;

use super::*;
use crate::tools::testing::{SERVICES, answering, answering_bytes, failure, github_token, run, through_broker};

fn units(text: &str) -> Vec<&str> {
    text.lines().map(|line| line.split(' ').next().unwrap()).collect()
}

#[tokio::test]
async fn list_services_filters_by_status_failed() {
    let runner = answering(SERVICES);

    let output = run(&ListServices, &runner, json!({"status": "failed"})).await.unwrap();

    assert_eq!(
        output.text,
        "unit=failing-job.service load=loaded active=failed sub=failed boot=disabled description=A job that keeps failing\n"
    );

    let running = run(&ListServices, &runner, json!({"status": "running"})).await.unwrap();
    assert!(units(&running.text).contains(&"unit=nginx.service"));
    assert!(!running.text.contains("failing-job"));
    assert!(!running.text.contains("rescue.service"));

    let everything = run(&ListServices, &runner, json!({"status": "all"})).await.unwrap();
    let default = run(&ListServices, &runner, json!({})).await.unwrap();
    assert_eq!(everything.text, default.text);
    assert!(everything.text.starts_with("unit=failing-job.service "));
}

#[tokio::test]
async fn list_services_filter_text_matches_names() {
    let runner = answering(SERVICES);

    let output = run(&ListServices, &runner, json!({"filter": "NGINX"})).await.unwrap();
    assert_eq!(units(&output.text), ["unit=nginx.service"]);

    let by_description = run(&ListServices, &runner, json!({"filter": "secure shell"})).await.unwrap();
    assert_eq!(units(&by_description.text), ["unit=ssh.service"]);

    let both = run(&ListServices, &runner, json!({"filter": "systemd", "status": "running"})).await.unwrap();
    assert_eq!(units(&both.text), ["unit=systemd-logind.service"]);

    let none = run(&ListServices, &runner, json!({"filter": "no-such-unit"})).await.unwrap();
    assert!(none.text.is_empty());
}

#[tokio::test]
async fn list_services_rejects_bad_filter_and_status_without_running_anything() {
    let runner = answering(SERVICES);
    let long = "x".repeat(101);

    for refused in [
        json!({"status": "Running"}),
        json!({"status": "stopped"}),
        json!({"status": 3}),
        json!({"filter": ""}),
        json!({"filter": long}),
        json!({"filter": "a\u{0}b"}),
        json!({"filter": ["nginx"]}),
    ] {
        assert!(ListServices.preview(&refused).is_err(), "{refused}");
        assert_eq!(failure(run(&ListServices, &runner, refused).await), "the arguments are not valid");
    }
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn a_filter_never_reaches_the_remote_command() {
    let runner = answering(SERVICES);
    let filter = "zz-marker; $(id) `id` '";

    run(&ListServices, &runner, json!({"filter": filter})).await.unwrap();

    assert!(!runner.commands()[0].contains("zz-marker"));
}

#[tokio::test]
async fn a_server_without_systemd_is_a_failed_result() {
    let runner = answering(SERVICES.replace("@@T:systemd\nyes\n", "@@T:systemd\n"));

    let reason = failure(run(&ListServices, &runner, json!({})).await);

    assert_eq!(reason, "the server's service manager is not recognised");
}

#[tokio::test]
async fn get_service_status_runs_exactly_status_command_for_the_unit() {
    let runner = answering_bytes(Some(3), b"nginx.service - A web server\n   Active: inactive (dead)\n", b"note\n");
    let unit = UnitName::new("nginx.service").unwrap();

    let output = run(&GetServiceStatus, &runner, json!({"unit": "nginx.service"})).await.unwrap();

    assert_eq!(runner.commands(), [status_command(porthmos_monitor::InitSystem::Systemd, &unit)]);
    assert_eq!(runner.shells(), ["sh -s"]);
    assert_eq!(
        output.text,
        "nginx.service - A web server\n   Active: inactive (dead)\nstderr:\nnote\nexit status: 3\n"
    );
    assert_eq!((output.status, output.stderr.as_str(), output.truncated), (Some(3), "", false));
    assert_eq!(
        GetServiceStatus.preview(&json!({"unit": "nginx.service"})).unwrap(),
        status_command(porthmos_monitor::InitSystem::Systemd, &unit)
    );
}

#[tokio::test]
async fn get_service_status_rejects_a_unit_that_is_not_a_service_name() {
    let runner = answering_bytes(Some(0), b"", b"");
    let hostile = ["-rf", "nginx", "a b.service", "x.service; id", &"a".repeat(100_000)];

    for unit in hostile {
        let arguments = json!({"unit": unit});
        assert_eq!(
            GetServiceStatus.preview(&arguments).unwrap_err(),
            ArgumentError::Invalid("unit".to_string()),
            "{unit:.20}"
        );
        assert_eq!(failure(run(&GetServiceStatus, &runner, arguments).await), "the arguments are not valid");
    }
    for unit in ["$(id).service", "a`id`.service", "a\nb.service", "--now.service", "a/b.service", ""] {
        assert!(GetServiceStatus.preview(&json!({"unit": unit})).is_err(), "{unit:?}");
    }
    assert_eq!(runner.calls(), 0);
}

#[test]
fn get_service_status_requires_a_text_unit() {
    assert_eq!(GetServiceStatus.preview(&json!({})).unwrap_err(), ArgumentError::Missing("unit".to_string()));
    assert_eq!(GetServiceStatus.preview(&json!({"unit": 7})).unwrap_err(), ArgumentError::Invalid("unit".to_string()));
    assert_eq!(
        GetServiceStatus.preview(&json!({"unit": null})).unwrap_err(),
        ArgumentError::Missing("unit".to_string())
    );
}

#[tokio::test]
async fn get_service_status_withholds_non_text_output_on_either_stream() {
    for (stdout, stderr) in
        [(&b"\xff\xfe"[..], &b""[..]), (&b"ok\0"[..], &b""[..]), (&b"ok"[..], &b"\xff"[..]), (&b"ok"[..], &b"a\0"[..])]
    {
        let runner = answering_bytes(Some(0), stdout, stderr);
        let result = run(&GetServiceStatus, &runner, json!({"unit": "nginx.service"})).await;
        assert_eq!(result, Err(ToolError::Withheld));
    }
}

#[tokio::test]
async fn a_missing_unit_reaches_the_agent_with_its_error_text_and_exit_status() {
    let runner = answering_bytes(Some(4), b"", b"Unit nope.service could not be found.\n");

    let result = through_broker(
        Subject::agent("diagnostics").with_roles([OWNER_ROLE]),
        &*runner,
        "get_service_status",
        json!({"unit": "nope.service"}),
    )
    .await
    .unwrap();

    assert_eq!(result.text, "stderr:\nUnit nope.service could not be found.\nexit status: 4\n");
}

#[tokio::test]
async fn stdout_without_a_final_newline_is_kept_apart_from_the_labels() {
    let runner = answering_bytes(Some(0), b"active", b"warn");

    let output = run(&GetServiceStatus, &runner, json!({"unit": "nginx.service"})).await.unwrap();

    assert_eq!(output.text, "active\nstderr:\nwarn\nexit status: 0\n");
}

#[tokio::test]
async fn a_status_command_without_an_exit_status_fails_with_a_fixed_reason() {
    let runner = answering_bytes(None, b"nginx.service - A web server\n", b"");

    let reason = failure(run(&GetServiceStatus, &runner, json!({"unit": "nginx.service"})).await);

    assert_eq!(reason, "the command did not report an exit status");
}

#[tokio::test]
async fn a_secret_on_the_status_error_stream_is_redacted_by_the_broker() {
    let token = github_token();
    let runner = answering_bytes(Some(1), b"", format!("leaked {token}\n").as_bytes());

    let result = through_broker(
        Subject::agent("diagnostics").with_roles([OWNER_ROLE]),
        &*runner,
        "get_service_status",
        json!({"unit": "a.service"}),
    )
    .await
    .unwrap();

    assert!(!result.text.contains('q'), "{}", result.text);
    assert_eq!(result.text, "stderr:\nleaked [REDACTED:github_token]\nexit status: 1\n");
    assert_eq!(result.redactions, 1);
}

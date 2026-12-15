use porthmos_ops::{OWNER_ROLE, Subject};
use serde_json::json;

use super::*;
use crate::tools::testing::{answering, answering_bytes, failure, github_token, run, through_broker};

const LISTING: &str = "@@T:os\nLinux\n@@T:access\ndirect\n@@T:containers\n\
aaa111222333444\tweb\tnginx:1.27\trunning\tUp 2 hours\t0.0.0.0:80->80/tcp\t\"shop\"\n\
bbb\tjob\talpine\texited\tExited (0)\t\t\"\"\n@@T:end\n";

const INSPECT: &str = "@@T:os\nLinux\n@@T:inspect\nimage\t\"postgres:16\"\nstate\t\"running\"\nexit\t0\n\
env\t\"POSTGRES_PASSWORD\"\nenv\t\"PATH\"\nport\t5432/tcp\n@@T:end\n";

fn inspect_saying(text: &str) -> String {
    format!("@@T:os\nLinux\n@@T:inspect\n{text}\n@@T:end\n")
}

#[tokio::test]
async fn list_containers_filters_and_never_uses_sudo() {
    let runner = answering(LISTING);

    let everything = run(&ListContainers, &runner, json!({})).await.unwrap();
    assert_eq!(
        everything.text,
        "name=web id=aaa111222333 image=nginx:1.27 state=running status=Up 2 hours ports=0.0.0.0:80->80/tcp project=shop\n\
         name=job id=bbb image=alpine state=exited status=Exited (0) ports= project=\n"
    );
    let stopped = run(&ListContainers, &runner, json!({"status": "stopped"})).await.unwrap();
    assert!(stopped.text.starts_with("name=job "));
    assert_eq!(stopped.text.lines().count(), 1);
    let named = run(&ListContainers, &runner, json!({"filter": "NGINX", "status": "running"})).await.unwrap();
    assert_eq!(named.text.lines().count(), 1);

    assert!(runner.commands().iter().all(|command| !command.contains("sudo")));
}

#[tokio::test]
async fn inspect_container_shows_environment_names_and_no_values() {
    let runner = answering(INSPECT);

    let output = run(&InspectContainer, &runner, json!({"container": "web"})).await.unwrap();

    assert!(output.text.contains("image=postgres:16\n"), "{}", output.text);
    assert!(output.text.contains("state=running\n"));
    assert!(output.text.contains("env_name POSTGRES_PASSWORD\n"));
    assert!(output.text.contains("env_name PATH\n"));
    assert!(output.text.contains("port 5432/tcp\n"));
    assert!(runner.commands()[0].contains(r#"index (split . "=") 0"#));
    assert!(!runner.commands()[0].contains("sudo"));
}

#[tokio::test]
async fn container_logs_are_bounded_and_include_error_output() {
    let runner = answering("first\nsecond\n");
    let output = run(&ReadContainerLogs, &runner, json!({"container": "web"})).await.unwrap();
    assert_eq!(output.text, "first\nsecond\n");
    assert!(!output.truncated);
    let command = runner.commands().remove(0);
    assert!(command.contains("docker logs --tail 200 web 2>&1 </dev/null | tail -c 262145"), "{command}");
    assert!(!command.contains("sudo"));

    let big = "x".repeat(99) + "\n";
    let big = big.repeat(3000);
    let runner = answering_bytes(Some(0), &big.as_bytes()[..262145], b"");
    let output = run(&ReadContainerLogs, &runner, json!({"container": "web", "lines": 2000})).await.unwrap();
    assert!(output.truncated);
    assert!(output.text.len() <= 262144);
    assert!(runner.commands()[0].contains("--tail 2000 "));
}

#[tokio::test]
async fn a_bad_container_name_or_line_count_runs_nothing() {
    let runner = answering(LISTING);

    for refused in [
        json!({}),
        json!({"container": "-f"}),
        json!({"container": "web; id"}),
        json!({"container": "$(id)"}),
        json!({"container": ""}),
        json!({"container": 3}),
    ] {
        assert!(InspectContainer.preview(&refused).is_err(), "{refused}");
        assert_eq!(failure(run(&InspectContainer, &runner, refused.clone()).await), "the arguments are not valid");
        assert_eq!(failure(run(&ReadContainerLogs, &runner, refused).await), "the arguments are not valid");
    }
    for refused in [json!({"container": "web", "lines": 0}), json!({"container": "web", "lines": 2001})] {
        assert_eq!(failure(run(&ReadContainerLogs, &runner, refused).await), "the arguments are not valid");
    }
    assert_eq!(failure(run(&ListContainers, &runner, json!({"status": "up"})).await), "the arguments are not valid");
    assert_eq!(runner.calls(), 0);
}

#[tokio::test]
async fn no_access_says_docker_needs_sudo() {
    let refused = answering("@@T:os\nLinux\n@@T:access\nrefused\n@@T:end\n");
    assert_eq!(failure(run(&ListContainers, &refused, json!({})).await), NEEDS_SUDO);

    let denied = "permission denied while trying to connect to the Docker daemon socket";
    let runner = answering(inspect_saying(denied));
    assert_eq!(failure(run(&InspectContainer, &runner, json!({"container": "web"})).await), NEEDS_SUDO);

    let runner = answering_bytes(Some(1), denied.as_bytes(), b"");
    assert_eq!(failure(run(&ReadContainerLogs, &runner, json!({"container": "web"})).await), NEEDS_SUDO);
    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn each_docker_problem_has_its_own_reason() {
    for (access, reason) in
        [("missing", "Docker is not installed on the server"), ("down", "Docker is not running on the server")]
    {
        let runner = answering(format!("@@T:os\nLinux\n@@T:access\n{access}\n@@T:end\n"));
        assert_eq!(failure(run(&ListContainers, &runner, json!({})).await), reason);
    }
    let runner = answering(inspect_saying("Error: No such object: web"));
    assert_eq!(
        failure(run(&InspectContainer, &runner, json!({"container": "web"})).await),
        "there is no such container"
    );
    let runner = answering_bytes(Some(1), b"Error: No such object: web", b"");
    assert_eq!(
        failure(run(&ReadContainerLogs, &runner, json!({"container": "web"})).await),
        "there is no such container"
    );
}

#[tokio::test]
async fn secrets_in_container_logs_are_redacted_through_the_broker() {
    let token = github_token();
    let runner = answering(format!("starting with token {token}\n"));

    let result = through_broker(
        Subject::agent("claude").with_roles([OWNER_ROLE]),
        runner.as_ref(),
        "read_container_logs",
        json!({"container": "web"}),
    )
    .await
    .unwrap();

    assert!(!result.text.contains(&token), "{}", result.text);
    assert!(result.redactions > 0);
    assert!(!format!("{result:?}").contains("starting with"));
}

#[cfg(unix)]
#[tokio::test]
async fn the_log_script_runs_in_a_real_shell_and_reports_errors_from_docker() {
    use std::os::unix::fs::PermissionsExt;

    use crate::tools::testing::LocalShell;

    let folder = tempfile::tempdir().unwrap();
    let docker = folder.path().join("docker");
    std::fs::write(
        &docker,
        "#!/bin/sh\n[ \"$1\" = inspect ] && { [ \"$5\" = ok ] && [ \"$6\" = web ] && exit 0; echo \"Error: No such object: $6\" >&2; exit 1; }\necho out; echo err >&2\n",
    )
    .unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", folder.path().display());
    let shell = LocalShell { cwd: None, path: Some(path) };
    let rules = porthmos_redact::PathRules::new(&[]);
    let context = ToolContext { runner: &shell, rules: &rules, desk: None };

    let output = ReadContainerLogs.call(&context, &json!({"container": "web"})).await.unwrap();
    assert_eq!(output.text, "out\nerr\n");
    let missing = ReadContainerLogs.call(&context, &json!({"container": "gone"})).await;
    assert_eq!(failure(missing), "there is no such container");
}

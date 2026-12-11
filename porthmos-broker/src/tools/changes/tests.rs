use std::sync::Arc;

use porthmos_redact::PathRules;
use porthmos_vfs::testing::FakeRunner;
use serde_json::{Value, json};

use super::*;
use crate::caution::rules::CommandRules;
use crate::tools::testing::{answering_bytes, output};

fn tool(name: &str) -> Arc<dyn Tool> {
    Registry::standard().get(name).unwrap().clone()
}

fn preview(name: &str, arguments: Value) -> Result<String, ArgumentError> {
    tool(name).preview(&arguments)
}

#[test]
fn every_change_tool_shows_exactly_the_command_it_will_run() {
    assert_eq!(preview("start_service", json!({"unit": "nginx.service"})).unwrap(), "systemctl start nginx.service");
    assert_eq!(
        preview("restart_service", json!({"unit": "nginx.service", "sudo": true})).unwrap(),
        "sudo -n systemctl restart nginx.service"
    );
    assert_eq!(preview("restart_container", json!({"container": "web"})).unwrap(), "docker restart web");
    assert_eq!(
        preview("execute_container_command", json!({"container": "web", "command": "ls 'a b'"})).unwrap(),
        "docker exec web sh -c 'ls '\\''a b'\\'''"
    );
}

#[test]
fn names_that_could_carry_a_second_command_are_refused() {
    for (name, arguments) in [
        ("stop_service", json!({"unit": "nginx.service; reboot"})),
        ("restart_container", json!({"container": "web && id"})),
        ("execute_container_command", json!({"container": "-it", "command": "id"})),
        ("write_file", json!({"path": "relative", "content": "x"})),
        ("write_file", json!({"path": "/tmp/a\nreboot", "content": "x"})),
        ("write_file", json!({"path": "/tmp/a", "content": "x\nPORTHMOS_END_OF_FILE\nreboot"})),
        ("start_service", json!({"unit": "nginx.service", "sudo": "yes"})),
        ("start_service", json!({"unit": "nginx.service", "extra": 1})),
    ] {
        assert!(preview(name, arguments.clone()).is_err(), "{name} {arguments}");
    }
}

#[test]
fn stopping_ssh_and_deleting_inside_a_container_always_ask() {
    assert!(tool("stop_service").caution(&json!({"unit": "sshd.service"})).is_some());
    assert!(tool("restart_service").caution(&json!({"unit": "nginx.service"})).is_none());
    let inside = json!({"container": "web", "command": "rm -rf /data"});
    assert_eq!(tool("execute_container_command").caution(&inside), Some(Caution::Removes));
    assert_eq!(tool("execute_container_command").caution(&json!({"container": "web", "command": "ls"})), None);
    assert_eq!(tool("write_file").caution(&json!({"path": "/tmp/a", "content": "x"})), Some(Caution::Overwrites));
    assert!(tool("write_file").elevated(&json!({"path": "/etc/a", "content": "x", "sudo": true})));
}

#[test]
fn a_refused_command_is_refused_inside_a_container_too() {
    let rules = CommandRules { allow: Vec::new(), deny: vec!["reboot".to_string()] };
    let inside = tool("execute_container_command").nested(&json!({"container": "web", "command": "reboot"})).unwrap();

    assert_eq!(rules.judge(&inside), crate::caution::rules::Ruling::Denied);
}

#[tokio::test]
async fn a_file_is_written_through_sh_only_to_its_real_path() {
    let runner = FakeRunner::new();
    runner.push(Ok(output(Some(0), b"/etc/app.conf\n", b"")));
    runner.push(Ok(output(Some(0), b"", b"")));
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner: runner.as_ref(), rules: &rules, desk: None };
    let arguments = json!({"path": "/etc/app.conf", "content": "a = '$HOME'\n"});

    tool("write_file").call(&context, &arguments).await.unwrap();

    assert_eq!(runner.shells().last().map(String::as_str), Some(SHELL_COMMAND));
    assert_eq!(
        runner.commands().last().unwrap(),
        "cat > '/etc/app.conf' <<'PORTHMOS_END_OF_FILE'\na = '$HOME'\nPORTHMOS_END_OF_FILE"
    );

    let linked = answering_bytes(Some(0), b"/root/other\n", b"");
    let context = ToolContext { runner: linked.as_ref(), rules: &rules, desk: None };
    assert!(tool("write_file").call(&context, &arguments).await.is_err());
    assert_eq!(linked.commands().len(), 1);
}

#[tokio::test]
async fn a_file_that_holds_secrets_is_never_written() {
    let runner = FakeRunner::new();
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner: runner.as_ref(), rules: &rules, desk: None };
    let arguments = json!({"path": "/root/.ssh/id_ed25519", "content": "key"});

    let outcome = tool("write_file").call(&context, &arguments).await;

    assert_eq!(outcome.unwrap_err(), ToolError::Withheld);
    assert!(runner.commands().is_empty());
}

#[test]
fn a_service_change_uses_the_servers_own_service_manager() {
    let restart = |arguments| preview("restart_service", arguments);

    assert_eq!(restart(json!({"unit": "nginx", "init": "openrc"})).unwrap(), "rc-service nginx restart");
    assert_eq!(
        restart(json!({"unit": "cron", "init": "procd", "sudo": true})).unwrap(),
        "sudo -n /etc/init.d/cron restart"
    );
    assert!(restart(json!({"unit": "nginx"})).is_err());
    assert!(restart(json!({"unit": "nginx", "init": "upstart"})).is_err());
}

#[test]
fn a_write_is_described_as_a_creation_or_a_diff() {
    use super::change_text;
    assert_eq!(change_text("/a", "", "x\ny", false), "Creates /a (2 lines)\n+x\n+y\n");
    let diff = change_text("/a", "one\ntwo\n", "one\n2\n", true);
    assert!(diff.starts_with("Overwrites /a (+1 -1)\n"), "{diff}");
    assert!(diff.contains("-two") && diff.contains("+2"), "{diff}");
    assert_eq!(change_text("/a", "same\n", "same", true), "Overwrites /a with identical content\n");
}

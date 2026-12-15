use std::sync::Arc;
#[cfg(unix)]
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

use std::time::Duration;

use anyhow::anyhow;
use porthmos_audit::Entry;
use porthmos_ops::Subject;
use porthmos_redact::PathRules;
use porthmos_vfs::testing::FakeRunner;
use porthmos_vfs::{CommandOutput, ErrorKind, ProtocolError};
#[cfg(unix)]
use porthmos_vfs::{CommandRunner, async_trait};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::broker::{Broker, BrokerError, Call, Consent, ConsentAnswer, ConsentRequest, ToolResult};
use crate::registry::Registry;
use crate::sink::{AuditSink, SinkError};
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};
use porthmos_ops::Policy;

pub(crate) const PROBE: &str = include_str!("fixtures/debian.txt");
pub(crate) const SERVICES: &str = include_str!("fixtures/services_debian.txt");
pub(crate) const PORTS: &str = include_str!("fixtures/ports_debian.txt");
pub(crate) const NOT_LINUX: &str = include_str!("fixtures/macos.txt");

pub(crate) fn token_in(command: &str) -> Option<String> {
    let start = command.find("@@")? + 2;
    Some(command[start..].chars().take_while(char::is_ascii_hexdigit).collect())
}

pub(crate) fn output(status: Option<u32>, stdout: &[u8], stderr: &[u8]) -> CommandOutput {
    CommandOutput { stdout: stdout.to_vec(), stderr: stderr.to_vec(), status }
}

pub(crate) fn answering(template: impl Into<String>) -> Arc<FakeRunner> {
    let template = template.into();
    let runner = FakeRunner::new();
    runner.respond_with(move |command| {
        let token = token_in(command).unwrap_or_else(|| "T".to_string());
        let filled = template.replace("@@T:", &format!("@@{token}:"));
        Ok(output(Some(0), filled.as_bytes(), b""))
    });
    runner
}

pub(crate) fn answering_bytes(status: Option<u32>, stdout: &[u8], stderr: &[u8]) -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.push(Ok(output(status, stdout, stderr)));
    runner
}

pub(crate) fn resolving(resolved: &str, read: &[u8], forbidden_in_reads: &'static [&'static str]) -> Arc<FakeRunner> {
    let resolved = format!("{resolved}\n");
    let read = read.to_vec();
    let runner = FakeRunner::new();
    runner.respond_with(move |command| {
        if command.starts_with("p=") {
            return Ok(output(Some(0), resolved.as_bytes(), b""));
        }
        for forbidden in forbidden_in_reads {
            assert!(!command.contains(forbidden), "a read command was issued: {command}");
        }
        Ok(output(Some(0), &read, b""))
    });
    runner
}

pub(crate) fn failing() -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.push(Err(ProtocolError::new(ErrorKind::Other, anyhow!("connection reset by peer"))));
    runner
}

pub(crate) fn with_processes(count: u32) -> String {
    let head = &PROBE[..PROBE.find("@@T:status").expect("the fixture has a status section")];
    let mut text = head.to_string();
    text.push_str("@@T:status\n");
    for pid in 1..=count {
        text.push_str(&format!("/proc/{pid}/status:Uid:\t1000\t1000\t1000\t1000\n"));
    }
    text.push_str("@@T:cmdline\n");
    for pid in 1..=count {
        text.push_str(&format!("/proc/{pid}/cmdline:worker-{pid} --flag\n"));
    }
    text.push_str("@@T:procs\n");
    for pid in 1..=count {
        text.push_str(&format!(
            "/proc/{pid}/stat:{pid} (worker{pid}) S 1 {pid} {pid} 0 -1 4194560 1000 0 0 0 10 5 0 0 20 0 1 0 5000 100000000 {} 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 1 1 1 1 1 1 0\n",
            100 + pid
        ));
    }
    text.push_str("\n@@T:end\n");
    text
}

pub(crate) async fn run(tool: &dyn Tool, runner: &FakeRunner, arguments: Value) -> Result<ToolOutput, ToolError> {
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner, rules: &rules, desk: None };
    tool.call(&context, &arguments).await
}

pub(crate) fn github_token() -> String {
    ["gh", "p_", &"q".repeat(36)].concat()
}

struct DiscardedAudit;

impl AuditSink for DiscardedAudit {
    fn append(&self, _entry: Entry) -> Result<(), SinkError> {
        Ok(())
    }
}

struct RefusedConsent;

#[async_trait::async_trait]
impl Consent for RefusedConsent {
    async fn ask(&self, _request: &ConsentRequest) -> ConsentAnswer {
        ConsentAnswer::Declined
    }
}

pub(crate) async fn through_broker(
    actor: Subject, runner: &dyn porthmos_vfs::CommandRunner, tool: &str, arguments: Value,
) -> Result<ToolResult, BrokerError> {
    let broker = Broker::new(
        Registry::standard(),
        Policy::default(),
        Arc::new(DiscardedAudit),
        Arc::new(RefusedConsent),
        Duration::from_secs(1),
    );
    let rules = PathRules::new(&[]);
    let (_keep_open, cancel) = oneshot::channel();
    broker
        .run(Call {
            subject: actor,
            connection: "box",
            tier: None,
            tool,
            arguments,
            runner: Some(runner),
            rules: &rules,
            desk: None,
            timeout: None,
            output_cap: None,
            mode: None,
            cancel,
        })
        .await
}

pub(crate) fn failure(result: Result<ToolOutput, ToolError>) -> String {
    match result {
        Err(ToolError::Failed(reason)) => reason,
        other => panic!("expected a failed result, got {other:?}"),
    }
}

#[cfg(unix)]
pub(crate) struct LocalShell {
    pub cwd: Option<PathBuf>,
    pub path: Option<String>,
}

#[cfg(unix)]
#[async_trait]
impl CommandRunner for LocalShell {
    async fn run_with_input(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let mut process = Command::new("sh");
        if input.is_empty() {
            process.arg("-c").arg(command).stdin(Stdio::null());
        } else {
            process.arg("-s").stdin(Stdio::piped());
        }
        process.stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(cwd) = &self.cwd {
            process.current_dir(cwd);
        }
        if let Some(path) = &self.path {
            process.env("PATH", path);
        }
        let mut child = process.spawn().map_err(|error| ProtocolError::new(ErrorKind::Other, error))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).map_err(|error| ProtocolError::new(ErrorKind::Other, error))?;
        }
        let finished = child.wait_with_output().map_err(|error| ProtocolError::new(ErrorKind::Other, error))?;
        Ok(CommandOutput {
            stdout: finished.stdout,
            stderr: finished.stderr,
            status: finished.status.code().and_then(|code| u32::try_from(code).ok()),
        })
    }
}

#[cfg(unix)]
pub(crate) async fn run_on(
    tool: &dyn Tool, runner: &dyn porthmos_vfs::CommandRunner, arguments: Value,
) -> Result<ToolOutput, ToolError> {
    let rules = PathRules::new(&[]);
    let context = ToolContext { runner, rules: &rules, desk: None };
    tool.call(&context, &arguments).await
}

#[cfg(unix)]
pub(crate) fn without_readlink(root: &std::path::Path) -> String {
    with_shims(root, &[("readlink", "exit 1"), ("realpath", "exit 1")])
}

#[cfg(unix)]
pub(crate) fn with_shims(root: &std::path::Path, shims: &[(&str, &str)]) -> String {
    use std::os::unix::fs::PermissionsExt;

    let directory = root.join("shims");
    std::fs::create_dir(&directory).unwrap();
    for (name, body) in shims {
        let file = directory.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    format!("{}:/usr/bin:/bin", directory.display())
}

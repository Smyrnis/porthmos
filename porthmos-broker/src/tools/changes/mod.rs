use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{ContainerRef, Privilege, SHELL_COMMAND, ServiceVerb, service_line};
use porthmos_vfs::CommandOutput;
use serde_json::Value;

use super::services::named_service;
use super::{PATH_CHARS, bad_arguments, failed};
use crate::arguments::{ArgumentError, Arguments};
use crate::caution::{Caution, caution};
use crate::policy::Risk;
use crate::quote::shell_quote;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const CONTAINER_CHARS: usize = 255;
const EXEC_CHARS: usize = 16 * 1024;
const CONTENT_CHARS: usize = 64 * 1024;
const END: &str = "PORTHMOS_END_OF_FILE";

const SERVICE_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string","maxLength":256},"init":{"type":"string","enum":["systemd","openrc","runit","sysv","procd"],"description":"Only when list_services reported one."},"sudo":{"type":"boolean","description":"Run with sudo -n. Needed when the connection is not root."},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["unit"],"additionalProperties":false}"#;
const RESTART_SCHEMA: &str = r#"{"type":"object","properties":{"container":{"type":"string","maxLength":255},"sudo":{"type":"boolean","description":"Run with sudo -n, when Docker needs it."},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["container"],"additionalProperties":false}"#;
const EXEC_SCHEMA: &str = r#"{"type":"object","properties":{"container":{"type":"string","maxLength":255},"command":{"type":"string","maxLength":16384},"sudo":{"type":"boolean","description":"Run docker with sudo -n, when Docker needs it."},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["container","command"],"additionalProperties":false}"#;
const WRITE_SCHEMA: &str = r#"{"type":"object","properties":{"path":{"type":"string","maxLength":4096},"content":{"type":"string","maxLength":65536},"sudo":{"type":"boolean","description":"Write with sudo -n."},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["path","content"],"additionalProperties":false}"#;

pub(super) fn register(registry: &mut Registry) {
    for (name, verb, description) in [
        ("start_service", ServiceVerb::Start, "Start one service on the connected server."),
        ("stop_service", ServiceVerb::Stop, "Stop one service on the connected server."),
        ("restart_service", ServiceVerb::Restart, "Restart one service on the connected server."),
    ] {
        registry.register(Arc::new(ServiceChange { name, verb, description }));
    }
    registry.register(Arc::new(RestartContainer));
    registry.register(Arc::new(ExecInContainer));
    registry.register(Arc::new(WriteFile));
}

fn parsed<'a>(arguments: &'a Value, fields: &[&str]) -> Result<Arguments<'a>, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    let allowed: Vec<&str> = fields.iter().copied().chain(["sudo", "verify", "undo"]).collect();
    parsed.reject_unknown(&allowed)?;
    parsed.follow_up()?;
    Ok(parsed)
}

fn prefix(parsed: &Arguments<'_>) -> Result<&'static str, ArgumentError> {
    Ok(if parsed.flag("sudo")? { "sudo -n " } else { "" })
}

fn invalid(field: &str) -> ArgumentError {
    ArgumentError::Invalid(field.to_string())
}

fn container(parsed: &Arguments<'_>) -> Result<ContainerRef, ArgumentError> {
    ContainerRef::new(parsed.text("container", CONTAINER_CHARS)?).ok_or_else(|| invalid("container"))
}

fn ran(output: CommandOutput) -> ToolOutput {
    ToolOutput {
        text: String::from_utf8_lossy(&output.stdout).into_owned(),
        status: output.status,
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        ..ToolOutput::default()
    }
}

async fn execute(context: &ToolContext<'_>, command: &str) -> Result<ToolOutput, ToolError> {
    context.runner.run(command).await.map(ran).map_err(|_| failed("the command could not be run"))
}

pub(crate) struct ServiceChange {
    name: &'static str,
    verb: ServiceVerb,
    description: &'static str,
}

#[async_trait]
impl Tool for ServiceChange {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        SERVICE_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let parsed = parsed(arguments, &["unit", "init"])?;
        let (init, unit) = named_service(&parsed)?;
        let privilege = if parsed.flag("sudo")? { Privilege::Sudo } else { Privilege::Direct };
        Ok(service_line(init, self.verb, &unit, privilege))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        execute(context, &self.preview(arguments).map_err(bad_arguments)?).await
    }
}

pub(crate) struct RestartContainer;

#[async_trait]
impl Tool for RestartContainer {
    fn name(&self) -> &'static str {
        "restart_container"
    }

    fn description(&self) -> &'static str {
        "Restart one Docker container on the connected server."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        RESTART_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let parsed = parsed(arguments, &["container"])?;
        Ok(format!("{}docker restart {}", prefix(&parsed)?, container(&parsed)?.as_str()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        execute(context, &self.preview(arguments).map_err(bad_arguments)?).await
    }
}

pub(crate) struct ExecInContainer;

#[async_trait]
impl Tool for ExecInContainer {
    fn name(&self) -> &'static str {
        "execute_container_command"
    }

    fn description(&self) -> &'static str {
        "Run a shell command inside one running Docker container with sh -c and return its output and exit status."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        EXEC_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let parsed = parsed(arguments, &["container", "command"])?;
        let command = parsed.text("command", EXEC_CHARS)?;
        let (sudo, container) = (prefix(&parsed)?, container(&parsed)?);
        Ok(format!("{sudo}docker exec {} sh -c {}", container.as_str(), shell_quote(command)))
    }

    fn nested(&self, arguments: &Value) -> Option<String> {
        arguments.get("command").and_then(Value::as_str).map(str::to_string)
    }

    fn caution(&self, arguments: &Value) -> Option<Caution> {
        self.nested(arguments).and_then(|inner| caution(&inner))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        execute(context, &self.preview(arguments).map_err(bad_arguments)?).await
    }
}

const CURRENT_FILE_BYTES: usize = 65536;
const DIFF_CONTEXT_LINES: usize = 2;
const DIFF_MAX_LINES: usize = 200;

/// "Creates /x (3 lines)" or "Overwrites /x (+2 -1)" followed by the changed lines.
fn change_text(path: &str, current: &str, content: &str, exists: bool) -> String {
    let content = if content.ends_with('\n') { content.to_string() } else { format!("{content}\n") };
    if !exists {
        let body: String = content.lines().take(DIFF_MAX_LINES).map(|line| format!("+{line}\n")).collect();
        return format!("Creates {path} ({} lines)\n{body}", content.lines().count());
    }
    let diff = similar::TextDiff::from_lines(current, content.as_str());
    let (mut added, mut removed) = (0, 0);
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Insert => added += 1,
            similar::ChangeTag::Delete => removed += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    if added + removed == 0 {
        return format!("Overwrites {path} with identical content\n");
    }
    let unified = diff.unified_diff().context_radius(DIFF_CONTEXT_LINES).to_string();
    let shown: Vec<&str> = unified.lines().skip(2).take(DIFF_MAX_LINES).collect();
    format!("Overwrites {path} (+{added} -{removed})\n{}\n", shown.join("\n"))
}

struct Write<'a> {
    path: &'a str,
    content: &'a str,
    sudo: bool,
}

impl Write<'_> {
    fn script(&self) -> String {
        let (path, content) = (shell_quote(self.path), self.content.strip_suffix('\n').unwrap_or(self.content));
        let target = if self.sudo { format!("sudo -n tee -- {path} >/dev/null") } else { format!("cat > {path}") };
        format!("{target} <<'{END}'\n{content}\n{END}")
    }
}

fn write_arguments(arguments: &Value) -> Result<Write<'_>, ArgumentError> {
    let parsed = parsed(arguments, &["path", "content"])?;
    let path = parsed.text("path", PATH_CHARS)?;
    if !path.starts_with('/') || path.ends_with('/') || path.chars().any(char::is_control) {
        return Err(invalid("path"));
    }
    let content = parsed.text("content", CONTENT_CHARS)?;
    if content.lines().any(|line| line == END) {
        return Err(invalid("content"));
    }
    Ok(Write { path, content, sudo: parsed.flag("sudo")? })
}

pub(crate) struct WriteFile;

#[async_trait]
impl Tool for WriteFile {
    fn name(&self) -> &'static str {
        "write_file"
    }

    fn description(&self) -> &'static str {
        "Create or replace one text file on the connected server with the given content, which ends with a newline once written. The path must be absolute and must not go through a symbolic link. Always needs the user's approval."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        WRITE_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        write_arguments(arguments).map(|write| write.script())
    }

    fn caution(&self, _arguments: &Value) -> Option<Caution> {
        Some(Caution::Overwrites)
    }

    fn elevated(&self, arguments: &Value) -> bool {
        write_arguments(arguments).is_ok_and(|write| write.sudo)
    }

    async fn describe_change(&self, context: &ToolContext<'_>, arguments: &Value) -> Option<String> {
        let write = write_arguments(arguments).ok()?;
        let read = super::resolve::read_resolved(context, write.path, |quoted| {
            format!("head -c {} -- {quoted}", CURRENT_FILE_BYTES + 1)
        })
        .await;
        let (current, exists) = match read {
            Ok(read) if read.path != write.path => return None,
            Ok(read) if read.output.status == Some(0) => {
                let text = String::from_utf8(read.output.stdout).ok()?;
                if text.len() > CURRENT_FILE_BYTES {
                    return None;
                }
                (text, true)
            }
            Ok(_) => (String::new(), false),
            Err(_) => return None,
        };
        Some(change_text(write.path, &current, write.content, exists))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let write = write_arguments(arguments).map_err(bad_arguments)?;
        if context.rules.withheld(write.path) {
            return Err(ToolError::Withheld);
        }
        let resolved = super::resolve::resolved_path(context, write.path).await?;
        if resolved != write.path {
            return Err(failed("the path goes through a link; give the real path instead"));
        }
        let output = context.runner.run_with_input(SHELL_COMMAND, write.script().as_bytes()).await;
        output.map(ran).map_err(|_| failed("the file could not be written"))
    }
}

#[cfg(test)]
mod tests;

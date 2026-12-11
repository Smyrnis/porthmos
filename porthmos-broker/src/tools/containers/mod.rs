use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{
    ContainerDetails, ContainerFilter, ContainerRef, DockerProblem, ParsedContainers, ParsedInspect, Privilege,
    SudoFallback, Token, arranged_containers, change_script, containers_command, docker_problem, inspect_command,
    parse_containers, parse_inspect,
};
use serde_json::Value;

use super::logs::{LOG_BYTES, finish};
use super::{
    FILTER_CHARS, bad_arguments, exited_cleanly, failed, lines, preview_token, report, run, run_for_text, word,
};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const LIST_SCHEMA: &str = r#"{"type":"object","properties":{"filter":{"type":"string","maxLength":100},"status":{"type":"string","enum":["all","running","stopped"]}},"additionalProperties":false}"#;
const INSPECT_SCHEMA: &str = r#"{"type":"object","properties":{"container":{"type":"string","maxLength":255}},"required":["container"],"additionalProperties":false}"#;
const LOGS_SCHEMA: &str = r#"{"type":"object","properties":{"container":{"type":"string","maxLength":255},"lines":{"type":"integer","minimum":1,"maximum":2000}},"required":["container"],"additionalProperties":false}"#;
const CONTAINER_CHARS: usize = 255;
const STATUS_CHARS: usize = 16;
const SHORT_ID_CHARS: usize = 12;
const DEFAULT_LINES: u64 = 200;
const MAX_LINES: u64 = 2000;

const NEEDS_SUDO: &str = "Docker needs sudo on this server, which this tool does not use";
const NOT_INSTALLED: &str = "Docker is not installed on the server";
const NOT_RUNNING: &str = "Docker is not running on the server";
const NO_SUCH_CONTAINER: &str = "there is no such container";
const NOT_LINUX: &str = "the server is not running Linux";
const UNREADABLE: &str = "the server output could not be read";

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(ListContainers));
    registry.register(Arc::new(InspectContainer));
    registry.register(Arc::new(ReadContainerLogs));
}

fn problem(found: DockerProblem) -> ToolError {
    failed(match found {
        DockerProblem::NoDocker => NOT_INSTALLED,
        DockerProblem::NotRunning => NOT_RUNNING,
        DockerProblem::NoAccess => NEEDS_SUDO,
        DockerProblem::NoSuchContainer => NO_SUCH_CONTAINER,
    })
}

fn list_arguments(arguments: &Value) -> Result<(Option<String>, ContainerFilter), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["filter", "status"])?;
    let filter = parsed.optional_text("filter", FILTER_CHARS)?.map(str::to_string);
    let status = match parsed.optional_text("status", STATUS_CHARS)? {
        None | Some("all") => ContainerFilter::All,
        Some("running") => ContainerFilter::Running,
        Some("stopped") => ContainerFilter::Stopped,
        Some(_) => return Err(ArgumentError::Invalid("status".to_string())),
    };
    Ok((filter, status))
}

fn named(parsed: &Arguments<'_>) -> Result<ContainerRef, ArgumentError> {
    ContainerRef::new(parsed.text("container", CONTAINER_CHARS)?)
        .ok_or_else(|| ArgumentError::Invalid("container".to_string()))
}

fn container_argument(arguments: &Value) -> Result<ContainerRef, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["container"])?;
    named(&parsed)
}

fn logs_arguments(arguments: &Value) -> Result<(ContainerRef, u64), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["container", "lines"])?;
    let lines = parsed.number("lines", 1..=MAX_LINES)?.unwrap_or(DEFAULT_LINES);
    Ok((named(&parsed)?, lines))
}

fn list_script(token: &Token) -> String {
    containers_command(token, SudoFallback::Never)
}

fn logs_script(container: &ContainerRef, lines: u64) -> String {
    let container = container.as_str();
    let tail = LOG_BYTES + 1;
    change_script(&format!(
        "o=$(docker inspect --type container --format ok {container} 2>&1 </dev/null) || {{ printf '%s\\n' \"$o\"; exit 1; }}\ndocker logs --tail {lines} {container} 2>&1 </dev/null | tail -c {tail}"
    ))
}

fn described(details: &ContainerDetails) -> String {
    let exit = details.exit_code.map(|code| code.to_string()).unwrap_or_default();
    let mut text = lines([
        format!("image={}", details.image),
        format!("created={}", details.created),
        format!("state={}", word(details.state)),
        format!("exit_code={exit}"),
        format!("restart_policy={}", details.restart_policy),
        format!("command={}", details.command),
        format!("compose_project={}", details.project.as_deref().unwrap_or_default()),
        format!("compose_service={}", details.service.as_deref().unwrap_or_default()),
    ]);
    for (label, entries) in [
        ("port", &details.ports),
        ("mount", &details.mounts),
        ("network", &details.networks),
        ("env_name", &details.env_names),
    ] {
        text.push_str(&lines(entries.iter().map(|entry| format!("{label} {entry}"))));
    }
    text
}

pub(crate) struct ListContainers;

#[async_trait]
impl Tool for ListContainers {
    fn name(&self) -> &'static str {
        "list_containers"
    }

    fn description(&self) -> &'static str {
        "List the Docker containers of the connected server with their state, image and published ports. The optional filter keeps containers whose name or image contains the text; the optional status is all, running or stopped. Never uses sudo."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        LIST_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        list_arguments(arguments)?;
        Ok(list_script(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (filter, status) = list_arguments(arguments).map_err(bad_arguments)?;
        let token = Token::new();
        let text = run_for_text(context, &list_script(&token)).await?;
        let snapshot = match parse_containers(text.as_bytes(), &token) {
            ParsedContainers::Linux(snapshot) => snapshot,
            ParsedContainers::NoDocker => return Err(problem(DockerProblem::NoDocker)),
            ParsedContainers::NotRunning => return Err(problem(DockerProblem::NotRunning)),
            ParsedContainers::NoAccess(_) => return Err(problem(DockerProblem::NoAccess)),
            ParsedContainers::Unsupported { .. } => return Err(failed(NOT_LINUX)),
            ParsedContainers::Garbled => return Err(failed(UNREADABLE)),
        };
        let shown = arranged_containers(&snapshot.containers, filter.as_deref().unwrap_or(""), status);
        let text = lines(shown.into_iter().map(|container| {
            format!(
                "name={} id={} image={} state={} status={} ports={} project={}",
                container.name,
                container.id.as_str().chars().take(SHORT_ID_CHARS).collect::<String>(),
                container.image,
                word(container.state),
                container.status,
                container.ports,
                container.project.as_deref().unwrap_or_default()
            )
        }));
        Ok(report(text, false))
    }
}

pub(crate) struct InspectContainer;

#[async_trait]
impl Tool for InspectContainer {
    fn name(&self) -> &'static str {
        "inspect_container"
    }

    fn description(&self) -> &'static str {
        "Show the settings of one Docker container on the connected server: state, command, ports, mounts, networks and the names of its environment variables. Values of environment variables are never shown. Never uses sudo."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        INSPECT_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        Ok(inspect_command(&preview_token(), &container_argument(arguments)?, Privilege::Direct))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let container = container_argument(arguments).map_err(bad_arguments)?;
        let token = Token::new();
        let text = run_for_text(context, &inspect_command(&token, &container, Privilege::Direct)).await?;
        match parse_inspect(text.as_bytes(), &token) {
            ParsedInspect::Found(details) => Ok(report(described(&details), false)),
            ParsedInspect::Problem(found) => Err(problem(found)),
            ParsedInspect::Unsupported => Err(failed(NOT_LINUX)),
            ParsedInspect::Garbled => Err(failed(UNREADABLE)),
        }
    }
}

pub(crate) struct ReadContainerLogs;

#[async_trait]
impl Tool for ReadContainerLogs {
    fn name(&self) -> &'static str {
        "read_container_logs"
    }

    fn description(&self) -> &'static str {
        "Read the most recent log lines of one Docker container on the connected server, standard and error output together. The optional lines (default 200, at most 2000) sets how many. Never uses sudo."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        LOGS_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let (container, lines) = logs_arguments(arguments)?;
        Ok(logs_script(&container, lines))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (container, lines) = logs_arguments(arguments).map_err(bad_arguments)?;
        let output = run(context, &logs_script(&container, lines)).await?;
        if output.status != Some(0) {
            if let Some(found) = docker_problem(&String::from_utf8_lossy(&output.stdout)) {
                return Err(problem(found));
            }
            exited_cleanly(output.status)?;
        }
        finish(output.stdout)
    }
}

#[cfg(test)]
mod tests;

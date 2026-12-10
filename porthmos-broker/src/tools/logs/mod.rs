use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{MAX_INITIAL_LINES, MAX_LOG_LINE_BYTES, SHELL_COMMAND, UnitName};
use porthmos_vfs::CommandOutput;
use serde_json::Value;

use super::resolve::{preview, read_resolved, resolved_path};
use super::{PATH_CHARS, bad_arguments, exited_cleanly, failed, plain_text, report, run};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::quote::shell_quote;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const READ_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string","maxLength":256},"path":{"type":"string","maxLength":4096},"lines":{"type":"integer","minimum":1,"maximum":2000}},"additionalProperties":false}"#;
const SEARCH_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string","maxLength":256},"path":{"type":"string","maxLength":4096},"pattern":{"type":"string","maxLength":200},"lines":{"type":"integer","minimum":1,"maximum":2000}},"required":["pattern"],"additionalProperties":false}"#;
const UNIT_CHARS: usize = 256;
const PATTERN_CHARS: usize = 200;
const DEFAULT_LINES: u64 = 200;
const MAX_LINES: u64 = 2000;
pub(super) const LOG_BYTES: usize = 262144;
const WINDOW_EXCEEDED: u32 = 3;
const FOLLOW_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string","maxLength":256},"path":{"type":"string","maxLength":4096},"seconds":{"type":"integer","minimum":1,"maximum":15}},"additionalProperties":false}"#;
const DEFAULT_SECONDS: u64 = 10;
const MAX_SECONDS: u64 = 15;
const NO_TIMEOUT: u32 = 4;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(ReadLogs));
    registry.register(Arc::new(SearchLogs));
    registry.register(Arc::new(FollowLogs));
}

enum Source {
    Unit(UnitName),
    Path(String),
}

struct Request {
    source: Source,
    lines: u64,
    pattern: Option<String>,
}

fn source(parsed: &Arguments<'_>) -> Result<Source, ArgumentError> {
    Ok(match (parsed.optional_text("unit", UNIT_CHARS)?, parsed.optional_text("path", PATH_CHARS)?) {
        (Some(unit), None) => {
            Source::Unit(UnitName::new(unit).ok_or_else(|| ArgumentError::Invalid("unit".to_string()))?)
        }
        (None, Some(path)) if !path.ends_with('/') => Source::Path(path.to_string()),
        (None, Some(_)) => return Err(ArgumentError::Invalid("path".to_string())),
        (None, None) => return Err(ArgumentError::Missing("unit or path".to_string())),
        (Some(_), Some(_)) => return Err(ArgumentError::Invalid("unit or path".to_string())),
    })
}

fn request(arguments: &Value, searching: bool) -> Result<Request, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(if searching {
        &["unit", "path", "pattern", "lines"]
    } else {
        &["unit", "path", "lines"]
    })?;
    let source = source(&parsed)?;
    let lines = parsed.number("lines", 1..=MAX_LINES)?.unwrap_or(DEFAULT_LINES);
    let pattern = if searching {
        let pattern = parsed.text("pattern", PATTERN_CHARS)?;
        if pattern.contains(['\n', '\r']) {
            return Err(ArgumentError::Invalid("pattern".to_string()));
        }
        Some(pattern.to_string())
    } else {
        None
    };
    Ok(Request { source, lines, pattern })
}

fn search_stage(pattern: Option<&str>) -> String {
    pattern.map_or_else(String::new, |pattern| format!(" | grep -a -F -e {}", shell_quote(pattern)))
}

fn journal_script(unit: &UnitName, request: &Request) -> String {
    let scanned = if request.pattern.is_some() { u64::from(MAX_INITIAL_LINES) } else { request.lines };
    let narrowed = if request.pattern.is_some() { format!(" | tail -n {}", request.lines) } else { String::new() };
    format!(
        "journalctl -n {scanned} --no-pager --all -o short-iso -u {} 2>&1{}{narrowed} | tail -c {}",
        shell_quote(unit.as_str()),
        search_stage(request.pattern.as_deref()),
        LOG_BYTES + 1
    )
}

fn file_script(quoted_path: &str, request: &Request) -> String {
    let checked = format!("[ -f {quoted_path} ] && [ -r {quoted_path} ] || exit 1;");
    match request.pattern.as_deref() {
        None => format!("{checked} tail -c {} -- {quoted_path} | tail -n {}", LOG_BYTES + 1, request.lines),
        Some(pattern) => format!(
            "{checked} s=$(wc -c < {quoted_path}); if [ $s -gt {LOG_BYTES} ]; then tail -c {LOG_BYTES} -- {quoted_path} | sed 1d; else tail -c {LOG_BYTES} -- {quoted_path}; fi{} | tail -n {}; [ $s -le {LOG_BYTES} ] || exit {WINDOW_EXCEEDED}",
            search_stage(Some(pattern)),
            request.lines
        ),
    }
}

pub(super) fn finish(mut bytes: Vec<u8>) -> Result<ToolOutput, ToolError> {
    let truncated = bytes.len() > LOG_BYTES;
    if truncated {
        let first_line = bytes.iter().position(|byte| *byte == b'\n').map_or(bytes.len(), |at| at + 1);
        bytes.drain(..first_line);
    }
    Ok(ToolOutput { line_limit: Some(MAX_LOG_LINE_BYTES), ..report(plain_text(bytes)?, truncated) })
}

fn preview_of(arguments: &Value, searching: bool) -> Result<String, ArgumentError> {
    let request = request(arguments, searching)?;
    Ok(match &request.source {
        Source::Unit(unit) => journal_script(unit, &request),
        Source::Path(path) => preview(path, |quoted| file_script(quoted, &request)),
    })
}

async fn call_logs(context: &ToolContext<'_>, arguments: &Value, searching: bool) -> Result<ToolOutput, ToolError> {
    let request = request(arguments, searching).map_err(bad_arguments)?;
    let (output, searched_file) = match &request.source {
        Source::Unit(unit) => (run(context, &journal_script(unit, &request)).await?, false),
        Source::Path(path) => {
            (read_resolved(context, path, |quoted| file_script(quoted, &request)).await?.output, searching)
        }
    };
    let window_exceeded = searched_file && output.status == Some(WINDOW_EXCEEDED);
    exited_cleanly(if window_exceeded { Some(0) } else { output.status })?;
    let mut finished = finish(output.stdout)?;
    finished.truncated |= window_exceeded;
    Ok(finished)
}

fn follow_request(arguments: &Value) -> Result<(Source, u64), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["unit", "path", "seconds"])?;
    let seconds = parsed.number("seconds", 1..=MAX_SECONDS)?.unwrap_or(DEFAULT_SECONDS);
    Ok((source(&parsed)?, seconds))
}

fn follow_script(command: &str) -> String {
    format!("command -v timeout >/dev/null 2>&1 || exit {NO_TIMEOUT}; {command} | tail -c {}", LOG_BYTES + 1)
}

fn follow_journal(unit: &UnitName, seconds: u64) -> String {
    let unit = shell_quote(unit.as_str());
    follow_script(&format!("timeout {seconds} journalctl -f -n 0 --all -o short-iso -u {unit} 2>&1"))
}

fn follow_file(quoted_path: &str, seconds: u64) -> String {
    let checked = format!("[ -f {quoted_path} ] && [ -r {quoted_path} ] || exit 1;");
    format!("{checked} {}", follow_script(&format!("timeout {seconds} tail -n 0 -F -- {quoted_path} 2>/dev/null")))
}

async fn watch(context: &ToolContext<'_>, script: String) -> Result<CommandOutput, ToolError> {
    let ran = context.runner.run_with_input(SHELL_COMMAND, script.as_bytes()).await;
    ran.map_err(|_| failed("the command could not be run"))
}

pub(crate) struct FollowLogs;

#[async_trait]
impl Tool for FollowLogs {
    fn name(&self) -> &'static str {
        "follow_logs"
    }

    fn description(&self) -> &'static str {
        "Watch one log on the connected server for a short time and return only the lines written meanwhile: give either a systemd service name as unit or a log file as path, never both. The optional seconds (default 10, at most 15) sets how long. Use it to see what a log says while something happens."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        FOLLOW_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let (source, seconds) = follow_request(arguments)?;
        Ok(match &source {
            Source::Unit(unit) => follow_journal(unit, seconds),
            Source::Path(path) => preview(path, |quoted| follow_file(quoted, seconds)),
        })
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (source, seconds) = follow_request(arguments).map_err(bad_arguments)?;
        let output = match &source {
            Source::Unit(unit) => watch(context, follow_journal(unit, seconds)).await?,
            Source::Path(path) => {
                if context.rules.withheld(path) {
                    return Err(ToolError::Withheld);
                }
                let resolved = resolved_path(context, path).await?;
                watch(context, follow_file(&shell_quote(&resolved), seconds)).await?
            }
        };
        if output.status == Some(NO_TIMEOUT) {
            return Err(failed("the server has no timeout command, so the log cannot be watched"));
        }
        exited_cleanly(output.status)?;
        finish(output.stdout)
    }
}

pub(crate) struct ReadLogs;

#[async_trait]
impl Tool for ReadLogs {
    fn name(&self) -> &'static str {
        "read_logs"
    }

    fn description(&self) -> &'static str {
        "Read the most recent lines of one log on the connected server: give either a systemd service name as unit or a log file as path, never both. The optional lines (default 200, at most 2000) sets how many; very long lines are cut and the result says when anything was cut."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        READ_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        preview_of(arguments, false)
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        call_logs(context, arguments, false).await
    }
}

pub(crate) struct SearchLogs;

#[async_trait]
impl Tool for SearchLogs {
    fn name(&self) -> &'static str {
        "search_logs"
    }

    fn description(&self) -> &'static str {
        "Search one log on the connected server for lines containing a fixed text: give either a systemd service name as unit or a log file as path, never both, never a directory. Only the most recent part of the log is searched. The optional lines (default 200, at most 2000) limits how many matches are returned, newest last."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        SEARCH_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        preview_of(arguments, true)
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        call_logs(context, arguments, true).await
    }
}

#[cfg(test)]
mod tests;

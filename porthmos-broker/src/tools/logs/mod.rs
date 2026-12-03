use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{MAX_INITIAL_LINES, MAX_LOG_LINE_BYTES, UnitName};
use serde_json::Value;

use super::resolve::{preview, read_resolved};
use super::{PATH_CHARS, bad_arguments, exited_cleanly, plain_text, report, run};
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

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(ReadLogs));
    registry.register(Arc::new(SearchLogs));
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

fn request(arguments: &Value, searching: bool) -> Result<Request, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(if searching {
        &["unit", "path", "pattern", "lines"]
    } else {
        &["unit", "path", "lines"]
    })?;
    let source = match (parsed.optional_text("unit", UNIT_CHARS)?, parsed.optional_text("path", PATH_CHARS)?) {
        (Some(unit), None) => {
            Source::Unit(UnitName::new(unit).ok_or_else(|| ArgumentError::Invalid("unit".to_string()))?)
        }
        (None, Some(path)) if !path.ends_with('/') => Source::Path(path.to_string()),
        (None, Some(_)) => return Err(ArgumentError::Invalid("path".to_string())),
        (None, None) => return Err(ArgumentError::Missing("unit or path".to_string())),
        (Some(_), Some(_)) => return Err(ArgumentError::Invalid("unit or path".to_string())),
    };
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

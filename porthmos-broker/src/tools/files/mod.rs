use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::resolve::{preview, read_resolved, resolved_path};
use super::{PATH_CHARS, bad_arguments, exited_cleanly, failed, lines, plain_text, report, run};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::quote::shell_quote;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const READ_SCHEMA: &str = r#"{"type":"object","properties":{"path":{"type":"string","maxLength":4096},"max_bytes":{"type":"integer","minimum":1,"maximum":262144},"offset":{"type":"integer","minimum":0}},"required":["path"],"additionalProperties":false}"#;
const LIST_SCHEMA: &str = r#"{"type":"object","properties":{"path":{"type":"string","maxLength":4096}},"required":["path"],"additionalProperties":false}"#;
const DEFAULT_MAX_BYTES: u64 = 65536;
const MAX_BYTES: u64 = 262144;
const MAX_OFFSET: u64 = 1 << 40;
const MAX_ENTRIES: usize = 1000;
const REDACTION_MARGIN: usize = 1024;
const WITHHELD_MARK: &str = " [withheld]";
const ENTRY_KINDS: [&str; 4] = ["file", "dir", "link", "other"];

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(ReadFile));
    registry.register(Arc::new(ListDirectory));
    registry.register(Arc::new(CompareFiles));
}

fn path_argument(arguments: &Value) -> Result<&str, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["path"])?;
    parsed.text("path", PATH_CHARS)
}

fn read_arguments(arguments: &Value) -> Result<(&str, usize, u64), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["path", "max_bytes", "offset"])?;
    let max = parsed.number("max_bytes", 1..=MAX_BYTES)?.unwrap_or(DEFAULT_MAX_BYTES);
    let offset = parsed.number("offset", 0..=MAX_OFFSET)?.unwrap_or(0);
    let path = parsed.text("path", PATH_CHARS)?;
    if path.ends_with('/') {
        return Err(ArgumentError::Invalid("path".to_string()));
    }
    Ok((path, max as usize, offset))
}

fn read_script(quoted_path: &str, max: usize, offset: u64) -> String {
    let head = max + REDACTION_MARGIN + 1;
    if offset == 0 {
        return format!("head -c {head} -- {quoted_path}");
    }
    format!("tail -c +{} -- {quoted_path} | head -c {head}", offset + 1)
}

fn list_script(quoted_directory: &str) -> String {
    format!(
        "cd -- {quoted_directory} || exit 1; for f in .[!.]* ..?* *; do case \"$f\" in *'\n'*) continue;; esac; if [ -L \"$f\" ]; then t=link; elif [ -d \"$f\" ]; then t=dir; elif [ -f \"$f\" ]; then t=file; elif [ -e \"$f\" ]; then t=other; else continue; fi; s=$(stat -c %s -- \"$f\" 2>/dev/null || stat -f %z -- \"$f\" 2>/dev/null || echo '?'); printf '%s\\t%s\\t%s\\n' \"$t\" \"$s\" \"$f\"; done | head -n {}",
        MAX_ENTRIES + 1
    )
}

fn clip(mut bytes: Vec<u8>, max: usize) -> (Vec<u8>, bool) {
    if bytes.len() <= max {
        return (bytes, false);
    }
    bytes.truncate(max);
    if let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    (bytes, true)
}

pub(crate) struct ReadFile;

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &'static str {
        "read_file"
    }

    fn description(&self) -> &'static str {
        "Read a text file on the connected server. The optional max_bytes (default 65536, at most 262144) limits how much is returned and the result says when it was cut; the optional offset (bytes to skip from the start, default 0) reads further into a long file. Files that commonly hold secrets, such as .env files and private keys, are never returned."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        READ_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let (path, max, offset) = read_arguments(arguments)?;
        Ok(preview(path, |quoted| read_script(quoted, max, offset)))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (path, max, offset) = read_arguments(arguments).map_err(bad_arguments)?;
        let read = read_resolved(context, path, |quoted| read_script(quoted, max, offset)).await?;
        exited_cleanly(read.output.status)?;
        let (bytes, truncated) = clip(read.output.stdout, max + REDACTION_MARGIN);
        Ok(ToolOutput { limit: Some(max), ..report(plain_text(bytes)?, truncated) })
    }
}

pub(crate) struct ListDirectory;

#[async_trait]
impl Tool for ListDirectory {
    fn name(&self) -> &'static str {
        "list_directory"
    }

    fn description(&self) -> &'static str {
        "List the entries of a directory on the connected server with their type (file, dir, link, other) and size in bytes. Entries that commonly hold secrets are listed as [withheld]: they exist but cannot be read."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        LIST_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        Ok(preview(path_argument(arguments)?, list_script))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let path = path_argument(arguments).map_err(bad_arguments)?;
        let listed = read_resolved(context, path, list_script).await?;
        exited_cleanly(listed.output.status)?;
        let text = plain_text(listed.output.stdout)?;
        let prefix = if listed.path.ends_with('/') { listed.path.clone() } else { format!("{}/", listed.path) };
        let mut shown = Vec::new();
        let mut truncated = false;
        for line in text.split_terminator('\n') {
            let mut parts = line.splitn(3, '\t');
            let (Some(kind), Some(size), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let size_is_valid = size == "?" || (!size.is_empty() && size.bytes().all(|byte| byte.is_ascii_digit()));
            if !ENTRY_KINDS.contains(&kind) || !size_is_valid || name.is_empty() {
                continue;
            }
            if shown.len() == MAX_ENTRIES {
                truncated = true;
                break;
            }
            let mark = if context.rules.withheld(&format!("{prefix}{name}")) { WITHHELD_MARK } else { "" };
            shown.push(format!("{kind}\t{size}\t{name}{mark}"));
        }
        Ok(report(lines(shown), truncated))
    }
}

const COMPARE_SCHEMA: &str = r#"{"type":"object","properties":{"first":{"type":"string","maxLength":4096},"second":{"type":"string","maxLength":4096}},"required":["first","second"],"additionalProperties":false}"#;
const COMPARE_BYTES: usize = 262144;
const NO_DIFF: u32 = 3;

fn compare_arguments(arguments: &Value) -> Result<(String, String), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["first", "second"])?;
    let first = parsed.text("first", PATH_CHARS)?.to_string();
    Ok((first, parsed.text("second", PATH_CHARS)?.to_string()))
}

fn compare_script(first: &str, second: &str) -> String {
    format!(
        "command -v diff >/dev/null 2>&1 || exit {NO_DIFF}; for f in {first} {second}; do [ -f \"$f\" ] && [ -r \"$f\" ] || exit 1; done; {{ diff -u -- {first} {second}; [ $? -le 1 ] || echo 'diff could not compare the files'; }} | head -c {}",
        COMPARE_BYTES + 1
    )
}

pub(crate) struct CompareFiles;

#[async_trait]
impl Tool for CompareFiles {
    fn name(&self) -> &'static str {
        "compare_files"
    }

    fn description(&self) -> &'static str {
        "Show the differences between two text files on the connected server as a unified diff. Files that commonly hold secrets are withheld."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        COMPARE_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        let (first, second) = compare_arguments(arguments)?;
        Ok(compare_script(&shell_quote(&first), &shell_quote(&second)))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (first, second) = compare_arguments(arguments).map_err(bad_arguments)?;
        if context.rules.withheld(&first) || context.rules.withheld(&second) {
            return Err(ToolError::Withheld);
        }
        let first = shell_quote(&resolved_path(context, &first).await?);
        let second = shell_quote(&resolved_path(context, &second).await?);
        let output = run(context, &compare_script(&first, &second)).await?;
        if output.status == Some(NO_DIFF) {
            return Err(failed("the server has no diff command"));
        }
        exited_cleanly(output.status)?;
        let mut bytes = output.stdout;
        let truncated = bytes.len() > COMPARE_BYTES;
        bytes.truncate(COMPARE_BYTES);
        let text = String::from_utf8_lossy(&bytes);
        if text.contains('\0') {
            return Err(ToolError::Withheld);
        }
        let text = if text.is_empty() { "the files are the same\n".to_string() } else { text.into_owned() };
        Ok(report(text, truncated))
    }
}

#[cfg(test)]
mod tests;

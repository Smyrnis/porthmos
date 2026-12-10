use porthmos_monitor::{POLL_TIMEOUT, SHELL_COMMAND, Token};
use porthmos_vfs::CommandOutput;
use serde_json::Value;
use tokio::time::timeout;

use crate::arguments::{ArgumentError, Arguments};
use crate::registry::Registry;
use crate::tool::{ToolContext, ToolError, ToolOutput};

mod changes;
mod command;
mod containers;
mod desk;
mod files;
mod logs;
mod ports;
mod resolve;
mod server;
mod services;
#[cfg(test)]
mod testing;

const PREVIEW_TOKEN: &str = "00000000000000000000000000000000";
const FILTER_CHARS: usize = 100;
const PATH_CHARS: usize = 4096;

pub(crate) fn register(registry: &mut Registry) {
    server::register(registry);
    services::register(registry);
    ports::register(registry);
    files::register(registry);
    logs::register(registry);
    containers::register(registry);
    command::register(registry);
    changes::register(registry);
    desk::register(registry);
}

fn report(text: String, truncated: bool) -> ToolOutput {
    ToolOutput { text, truncated, status: Some(0), ..ToolOutput::default() }
}

fn failed(reason: &str) -> ToolError {
    ToolError::Failed(reason.to_string())
}

fn word(state: impl std::fmt::Debug) -> String {
    format!("{state:?}").to_lowercase()
}

fn bad_arguments(_: ArgumentError) -> ToolError {
    failed("the arguments are not valid")
}

fn preview_token() -> Token {
    Token::from_hex(PREVIEW_TOKEN).expect("the preview token is hexadecimal")
}

fn no_arguments(arguments: &Value) -> Result<(), ArgumentError> {
    Arguments::new(arguments)?.reject_unknown(&[])
}

fn filter_argument(arguments: &Value) -> Result<Option<String>, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["filter"])?;
    Ok(parsed.optional_text("filter", FILTER_CHARS)?.map(str::to_string))
}

async fn run(context: &ToolContext<'_>, script: &str) -> Result<CommandOutput, ToolError> {
    match timeout(POLL_TIMEOUT, context.runner.run_with_input(SHELL_COMMAND, script.as_bytes())).await {
        Err(_) => Err(failed("the command timed out")),
        Ok(Err(_)) => Err(failed("the command could not be run")),
        Ok(Ok(output)) => Ok(output),
    }
}

fn plain_text(bytes: Vec<u8>) -> Result<String, ToolError> {
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Ok(text),
        _ => Err(ToolError::Withheld),
    }
}

fn exited_cleanly(status: Option<u32>) -> Result<(), ToolError> {
    match status {
        Some(0) => Ok(()),
        _ => Err(failed("the command exited with an error")),
    }
}

async fn run_for_text(context: &ToolContext<'_>, script: &str) -> Result<String, ToolError> {
    let output = run(context, script).await?;
    exited_cleanly(output.status)?;
    plain_text(output.stdout)
}

fn lines(items: impl IntoIterator<Item = String>) -> String {
    let mut text = String::new();
    for item in items {
        text.push_str(&item);
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests;

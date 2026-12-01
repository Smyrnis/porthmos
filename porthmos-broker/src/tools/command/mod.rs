use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::{bad_arguments, failed};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const COMMAND_CHARS: usize = 1_048_576;
const SCHEMA: &str = r#"{"type":"object","properties":{"command":{"type":"string","maxLength":1048576}},"required":["command"],"additionalProperties":false}"#;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(RunCommand));
}

fn command_argument(arguments: &Value) -> Result<&str, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["command"])?;
    parsed.text("command", COMMAND_CHARS)
}

pub(crate) struct RunCommand;

#[async_trait]
impl Tool for RunCommand {
    fn name(&self) -> &'static str {
        "run_command"
    }

    fn description(&self) -> &'static str {
        "Run a shell command on the connected server exactly as written and return its output, error output and exit status. Only the owner can use this tool."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        command_argument(arguments).map(str::to_string)
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let command = command_argument(arguments).map_err(bad_arguments)?;
        let output = context.runner.run(command).await.map_err(|_| failed("the command could not be run"))?;
        Ok(ToolOutput {
            text: String::from_utf8_lossy(&output.stdout).into_owned(),
            truncated: false,
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            ..ToolOutput::default()
        })
    }
}

#[cfg(test)]
mod tests;

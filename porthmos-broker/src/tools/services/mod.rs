use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{
    ParsedServices, StatusFilter, Token, UnitName, arranged_units, parse_services, services_command, status_command,
};
use serde_json::Value;

use super::{FILTER_CHARS, bad_arguments, failed, lines, plain_text, preview_token, report, run, run_for_text, word};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const LIST_SCHEMA: &str = r#"{"type":"object","properties":{"filter":{"type":"string","maxLength":100},"status":{"type":"string","enum":["all","running","failed"]}},"additionalProperties":false}"#;
const STATUS_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string","maxLength":256}},"required":["unit"],"additionalProperties":false}"#;
const UNIT_CHARS: usize = 256;
const STATUS_CHARS: usize = 16;
const STDERR_LABEL: &str = "stderr:\n";
const STATUS_LABEL: &str = "exit status: ";

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(ListServices));
    registry.register(Arc::new(GetServiceStatus));
}

fn list_arguments(arguments: &Value) -> Result<(Option<String>, StatusFilter), ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["filter", "status"])?;
    let filter = parsed.optional_text("filter", FILTER_CHARS)?.map(str::to_string);
    let status = match parsed.optional_text("status", STATUS_CHARS)? {
        None | Some("all") => StatusFilter::All,
        Some("running") => StatusFilter::Running,
        Some("failed") => StatusFilter::Failed,
        Some(_) => return Err(ArgumentError::Invalid("status".to_string())),
    };
    Ok((filter, status))
}

fn unit_argument(arguments: &Value) -> Result<UnitName, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["unit"])?;
    UnitName::new(parsed.text("unit", UNIT_CHARS)?).ok_or_else(|| ArgumentError::Invalid("unit".to_string()))
}

fn end_line(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}

pub(crate) struct ListServices;

#[async_trait]
impl Tool for ListServices {
    fn name(&self) -> &'static str {
        "list_services"
    }

    fn description(&self) -> &'static str {
        "List the systemd services of the connected server with their state. The optional filter keeps services whose name or description contains the text; the optional status is all, running or failed."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        LIST_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        list_arguments(arguments)?;
        Ok(services_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let (filter, status) = list_arguments(arguments).map_err(bad_arguments)?;
        let token = Token::new();
        let text = run_for_text(context, &services_command(&token)).await?;
        let snapshot = match parse_services(text.as_bytes(), &token) {
            ParsedServices::Linux(snapshot) => snapshot,
            ParsedServices::NoSystemd => return Err(failed("systemd is not available on the server")),
            ParsedServices::Unsupported { .. } => return Err(failed("the server is not running Linux")),
            ParsedServices::Garbled => return Err(failed("the server output could not be read")),
        };
        let shown = arranged_units(&snapshot.units, filter.as_deref().unwrap_or(""), status);
        let text = lines(shown.into_iter().map(|unit| {
            format!(
                "unit={} load={} active={} sub={} boot={} description={}",
                unit.name,
                unit.load,
                word(unit.active),
                unit.sub,
                unit.boot.map_or_else(|| "unknown".to_string(), word),
                unit.description
            )
        }));
        Ok(report(text, false))
    }
}

pub(crate) struct GetServiceStatus;

#[async_trait]
impl Tool for GetServiceStatus {
    fn name(&self) -> &'static str {
        "get_service_status"
    }

    fn description(&self) -> &'static str {
        "Show the systemd status of one service on the connected server, including its recent log lines. The unit must be a full service name such as nginx.service."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        STATUS_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        Ok(status_command(&unit_argument(arguments)?))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let unit = unit_argument(arguments).map_err(bad_arguments)?;
        let output = run(context, &status_command(&unit)).await?;
        let status = output.status.ok_or_else(|| failed("the command did not report an exit status"))?;
        let mut text = plain_text(output.stdout)?;
        let stderr = plain_text(output.stderr)?;
        end_line(&mut text);
        if !stderr.is_empty() {
            text.push_str(STDERR_LABEL);
            text.push_str(&stderr);
            end_line(&mut text);
        }
        text.push_str(&format!("{STATUS_LABEL}{status}\n"));
        Ok(ToolOutput { status: Some(status), ..report(text, false) })
    }
}

#[cfg(test)]
mod tests;

use std::sync::Arc;

use async_trait::async_trait;
use porthmos_monitor::{ParsedPorts, PortsSection, Token, arranged_sockets, parse_ports, ports_command};
use serde_json::Value;

use super::{bad_arguments, failed, filter_argument, lines, preview_token, report, run_for_text, word};
use crate::arguments::ArgumentError;
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const SCHEMA: &str =
    r#"{"type":"object","properties":{"filter":{"type":"string","maxLength":100}},"additionalProperties":false}"#;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(GetListeningPorts));
}

pub(crate) struct GetListeningPorts;

#[async_trait]
impl Tool for GetListeningPorts {
    fn name(&self) -> &'static str {
        "get_listening_ports"
    }

    fn description(&self) -> &'static str {
        "List the TCP and UDP sockets the connected server is listening on, with the owning process when it is visible. The optional filter keeps sockets whose address or process name contains the text."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        filter_argument(arguments)?;
        Ok(ports_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let filter = filter_argument(arguments).map_err(bad_arguments)?;
        let token = Token::new();
        let text = run_for_text(context, &ports_command(&token)).await?;
        let snapshot = match parse_ports(text.as_bytes(), &token) {
            ParsedPorts::Linux(snapshot) => snapshot,
            ParsedPorts::Unsupported { .. } => return Err(failed("the server is not running Linux")),
            ParsedPorts::Garbled => return Err(failed("the server output could not be read")),
        };
        if snapshot.problems.contains(&PortsSection::Sockets) {
            return Err(failed("the server did not report its sockets"));
        }
        let shown = arranged_sockets(&snapshot.listening, filter.as_deref().unwrap_or(""));
        let text = lines(shown.into_iter().map(|socket| {
            let owner = socket
                .owner
                .as_ref()
                .map_or_else(|| "unknown".to_string(), |(pid, name)| format!("{name} (pid {pid})"));
            format!("protocol={} local={} owner={}", word(socket.protocol), socket.local, owner)
        }));
        Ok(report(text, false))
    }
}

#[cfg(test)]
mod tests;

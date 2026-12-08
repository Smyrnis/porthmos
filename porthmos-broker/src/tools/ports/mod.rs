use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use porthmos_monitor::{
    Check, CheckKind, CheckOutcome, ParsedPorts, PortsSection, PortsSnapshot, SHELL_COMMAND, Token, arranged_sockets,
    check_script, parse_check, parse_ports, ports_command,
};
use serde_json::Value;
use tokio::time::timeout;

use super::{bad_arguments, failed, filter_argument, lines, no_arguments, preview_token, report, run_for_text, word};
use crate::arguments::{ArgumentError, Arguments};
use crate::caution::Caution;
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const NO_SCHEMA: &str = r#"{"type":"object","properties":{},"additionalProperties":false}"#;
const SCHEMA: &str =
    r#"{"type":"object","properties":{"filter":{"type":"string","maxLength":100}},"additionalProperties":false}"#;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(GetListeningPorts));
    registry.register(Arc::new(InspectNetwork));
    registry.register(Arc::new(CheckPort));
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

pub(crate) struct InspectNetwork;

#[async_trait]
impl Tool for InspectNetwork {
    fn name(&self) -> &'static str {
        "inspect_network"
    }

    fn description(&self) -> &'static str {
        "Show the network interfaces of the connected server with their addresses and traffic, and its current connections. Use get_listening_ports for what it listens on."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        NO_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        no_arguments(arguments)?;
        Ok(ports_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        no_arguments(arguments).map_err(bad_arguments)?;
        let snapshot = snapshot(context).await?;
        let interfaces = snapshot.interfaces.iter().map(|interface| {
            let up = interface.up.map_or("unknown", |up| if up { "up" } else { "down" });
            format!(
                "interface={} state={up} addresses={} received={} sent={}",
                interface.name,
                interface.addresses.join(","),
                interface.rx_bytes,
                interface.tx_bytes
            )
        });
        let connections = snapshot.connections.iter().map(|socket| {
            format!(
                "connection={} local={} remote={} state={}",
                word(socket.protocol),
                socket.local,
                socket.remote,
                word(socket.state)
            )
        });
        Ok(report(lines(interfaces.chain(connections)), false))
    }
}

async fn snapshot(context: &ToolContext<'_>) -> Result<PortsSnapshot, ToolError> {
    let token = Token::new();
    let text = run_for_text(context, &ports_command(&token)).await?;
    match parse_ports(text.as_bytes(), &token) {
        ParsedPorts::Linux(snapshot) => Ok(*snapshot),
        ParsedPorts::Unsupported { .. } => Err(failed("the server is not running Linux")),
        ParsedPorts::Garbled => Err(failed("the server output could not be read")),
    }
}

const CHECK_SCHEMA: &str = r#"{"type":"object","properties":{"host":{"type":"string","maxLength":253},"kind":{"type":"string","enum":["port","ping","lookup"]},"port":{"type":"integer","minimum":1,"maximum":65535},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["host"],"additionalProperties":false}"#;
const HOST_CHARS: usize = 253;
const KIND_CHARS: usize = 8;
const CHECK_TIME: Duration = Duration::from_secs(20);

fn check_arguments(arguments: &Value) -> Result<Check, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["host", "kind", "port", "verify", "undo"])?;
    parsed.follow_up()?;
    let kind = match parsed.optional_text("kind", KIND_CHARS)? {
        None | Some("port") => CheckKind::Port,
        Some("ping") => CheckKind::Ping,
        Some("lookup") => CheckKind::Lookup,
        Some(_) => return Err(ArgumentError::Invalid("kind".to_string())),
    };
    let port = parsed.number("port", 1..=65535)?.map(|port| port.to_string()).unwrap_or_default();
    let host = parsed.text("host", HOST_CHARS)?;
    Check::new(kind, host, &port).ok_or_else(|| ArgumentError::Invalid("host or port".to_string()))
}

fn outcome_text(check: &Check, outcome: CheckOutcome) -> String {
    let found = match outcome {
        CheckOutcome::Open { millis: Some(millis) } => format!("open, answered in {millis} ms"),
        CheckOutcome::Open { millis: None } => "open".to_string(),
        CheckOutcome::Refused => "refused".to_string(),
        CheckOutcome::TimedOut => "no answer in time".to_string(),
        CheckOutcome::Unreachable => "unreachable".to_string(),
        CheckOutcome::NotResolved => "the name does not resolve".to_string(),
        CheckOutcome::Replies { sent, received, average } => {
            format!("{received} of {sent} replied, average {} ms", average.unwrap_or_else(|| "unknown".to_string()))
        }
        CheckOutcome::NoReply { sent } => format!("no reply to {sent} packets"),
        CheckOutcome::Addresses(addresses) => addresses.join(", "),
        CheckOutcome::NoTool => "the server has no tool for this check".to_string(),
        CheckOutcome::Failed(reason) => format!("failed: {reason}"),
    };
    format!("{}: {found}\n", check.target())
}

pub(crate) struct CheckPort;

#[async_trait]
impl Tool for CheckPort {
    fn name(&self) -> &'static str {
        "check_port"
    }

    fn description(&self) -> &'static str {
        "From the connected server, test whether a TCP port of a host is open (kind port, needs port), ping a host (kind ping) or look up a name (kind lookup). It reaches out over the network, so it needs approval like a command."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        CHECK_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        check_arguments(arguments).map(|check| check_script(&check))
    }

    fn caution(&self, _arguments: &Value) -> Option<Caution> {
        None
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let check = check_arguments(arguments).map_err(bad_arguments)?;
        let script = check_script(&check);
        let ran = timeout(CHECK_TIME, context.runner.run_with_input(SHELL_COMMAND, script.as_bytes())).await;
        let output = match ran {
            Err(_) => return Err(failed("the check timed out")),
            Ok(Err(_)) => return Err(failed("the check could not be run")),
            Ok(Ok(output)) => output,
        };
        let outcome = parse_check(&check, &output.stdout).ok_or_else(|| failed("the check could not be read"))?;
        Ok(report(outcome_text(&check, outcome), false))
    }
}

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use porthmos_monitor::{MAX_PROCESSES, Parsed, Snapshot, Sort, Token, arranged, parse, probe_command};
use serde_json::Value;

use super::{bad_arguments, failed, lines, no_arguments, preview_token, report, run_for_text};
use crate::arguments::{ArgumentError, Arguments};
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const NO_ARGUMENTS_SCHEMA: &str = r#"{"type":"object","properties":{},"additionalProperties":false}"#;
const PROCESSES_SCHEMA: &str = r#"{"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":200}},"additionalProperties":false}"#;
const DEFAULT_PROCESSES: u64 = 50;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(GetServerInfo));
    registry.register(Arc::new(GetSystemMetrics));
    registry.register(Arc::new(ListProcesses));
}

async fn probe(context: &ToolContext<'_>) -> Result<Box<Snapshot>, ToolError> {
    let token = Token::new();
    let text = run_for_text(context, &probe_command(&token)).await?;
    match parse(text.as_bytes(), &token, None, Duration::ZERO) {
        Parsed::Linux { snapshot, .. } => Ok(snapshot),
        Parsed::Unsupported { .. } => Err(failed("the server is not running Linux")),
        Parsed::Garbled => Err(failed("the server output could not be read")),
    }
}

fn value<T: ToString>(found: Option<T>) -> String {
    found.map_or_else(|| "unknown".to_string(), |found| found.to_string())
}

pub(crate) struct GetServerInfo;

#[async_trait]
impl Tool for GetServerInfo {
    fn name(&self) -> &'static str {
        "get_server_info"
    }

    fn description(&self) -> &'static str {
        "Report the host name, operating system, kernel version, uptime and CPU core count of the connected server."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        NO_ARGUMENTS_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        no_arguments(arguments)?;
        Ok(probe_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        no_arguments(arguments).map_err(bad_arguments)?;
        let snapshot = probe(context).await?;
        let host = &snapshot.host;
        let text = lines([
            format!("hostname: {}", value(host.hostname.as_deref())),
            format!("os: {}", value(host.os.as_deref())),
            format!("kernel: {}", value(host.kernel.as_deref())),
            format!("uptime_seconds: {}", value(host.uptime_seconds)),
            format!("cpu_cores: {}", value(snapshot.cpu.cores)),
        ]);
        Ok(report(text, false))
    }
}

pub(crate) struct GetSystemMetrics;

#[async_trait]
impl Tool for GetSystemMetrics {
    fn name(&self) -> &'static str {
        "get_system_metrics"
    }

    fn description(&self) -> &'static str {
        "Report the load average, memory and swap use, and disk use of the connected server."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        NO_ARGUMENTS_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        no_arguments(arguments)?;
        Ok(probe_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        no_arguments(arguments).map_err(bad_arguments)?;
        let snapshot = probe(context).await?;
        let mut report_lines = Vec::new();
        report_lines.push(match snapshot.load {
            Some(load) => format!("load_average: {:.2} {:.2} {:.2}", load.one, load.five, load.fifteen),
            None => "load_average: unknown".to_string(),
        });
        match snapshot.memory {
            Some(memory) => {
                report_lines.push(format!("memory_total_bytes: {}", memory.total));
                report_lines.push(format!("memory_available_bytes: {}", memory.available));
                report_lines.push(format!("swap_total_bytes: {}", memory.swap_total));
                report_lines.push(format!("swap_free_bytes: {}", memory.swap_free));
            }
            None => report_lines.push("memory: unknown".to_string()),
        }
        for disk in &snapshot.disks {
            report_lines.push(format!(
                "disk: mount={} device={} used_bytes={} total_bytes={}",
                disk.mount, disk.device, disk.used, disk.total
            ));
        }
        Ok(report(lines(report_lines), false))
    }
}

fn limit_argument(arguments: &Value) -> Result<usize, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["limit"])?;
    let limit = parsed.number("limit", 1..=MAX_PROCESSES as u64)?.unwrap_or(DEFAULT_PROCESSES);
    Ok(limit as usize)
}

pub(crate) struct ListProcesses;

#[async_trait]
impl Tool for ListProcesses {
    fn name(&self) -> &'static str {
        "list_processes"
    }

    fn description(&self) -> &'static str {
        "List the processes running on the connected server, largest memory use first. The optional limit sets how many are shown, at most 200."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        PROCESSES_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        limit_argument(arguments)?;
        Ok(probe_command(&preview_token()))
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let limit = limit_argument(arguments).map_err(bad_arguments)?;
        let snapshot = probe(context).await?;
        let all = arranged(&snapshot.processes, Sort::Memory, "", None);
        let truncated = snapshot.processes.len() > limit;
        let text = lines(all.into_iter().take(limit).map(|process| {
            format!(
                "pid={} user={} memory_percent={:.1} nice={} name={} command={}",
                process.pid,
                process.user.clone().unwrap_or_else(|| process.uid.to_string()),
                process.memory_percent,
                process.nice,
                process.name,
                process.command
            )
        }));
        Ok(report(text, truncated))
    }
}

#[cfg(test)]
mod tests;

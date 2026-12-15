mod arguments;
mod broker;
mod desk;
mod quote;
mod registry;
mod sink;
mod tool;
mod tools;

pub use arguments::{ArgumentError, Arguments};
pub use broker::{
    ApprovedBy, Broker, BrokerError, CALLS_PER_CONNECTION, Call, Consent, ConsentAnswer, ConsentRequest, ToolResult,
};
pub use desk::{Desk, DeskRequest, TunnelDesk, TunnelDeskAction, TunnelRequest, TunnelWay};
pub use porthmos_ops::{
    Caution, CommandRules, ConnectionRule, Decision, DenyReason, Grant, Grants, Mode, OWNER_ROLE, Policy, Risk, Ruling,
    Subject, SubjectKind, Tier, caution, mode_word, parse_mode, stricter,
};
pub use quote::shell_quote;
pub use registry::{Registry, ToolInfo};
pub use sink::{AuditSink, SinkError};
pub use tool::{FollowUp, Tool, ToolContext, ToolError, ToolOutput};

static STANDARD: std::sync::LazyLock<Registry> = std::sync::LazyLock::new(Registry::standard);

pub fn change_preview(tool: &str, arguments: &serde_json::Value) -> Option<String> {
    let tool = STANDARD.get(tool).filter(|tool| tool.risk() == Risk::Execute)?;
    tool.preview(arguments).ok()
}

pub fn changes_server(tool: &str) -> bool {
    STANDARD.get(tool).is_some_and(|tool| tool.risk() == Risk::Execute)
}

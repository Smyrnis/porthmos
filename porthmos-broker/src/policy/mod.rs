use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use porthmos_audit::Actor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Dev,
    Staging,
    Prod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Read,
    Execute,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    // Only reading tools run; anything that changes a server is refused.
    ReadOnly,
    Ask,
    #[default]
    Auto,
    Allow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionRule {
    pub allow: Option<BTreeSet<String>>,
    pub deny: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub allow: BTreeSet<String>,
    pub deny: BTreeSet<String>,
    pub connections: BTreeMap<String, ConnectionRule>,
    pub default_timeout: Duration,
    pub max_timeout: Duration,
    pub output_cap: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            allow: BTreeSet::new(),
            deny: BTreeSet::new(),
            connections: BTreeMap::new(),
            default_timeout: Duration::from_secs(30),
            max_timeout: Duration::from_secs(120),
            output_cap: 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PolicyRequest<'a> {
    pub actor: &'a Actor,
    pub tool: &'a str,
    pub risk: Risk,
    pub connection: &'a str,
    pub tier: Option<Tier>,
    pub mode: Option<Mode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyReason {
    ToolDenied,
    ToolNotAllowed,
    ConnectionDenied,
    RiskNotPermitted,
    CommandDenied,
}

impl DenyReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DenyReason::ToolDenied => "tool_denied",
            DenyReason::ToolNotAllowed => "tool_not_allowed",
            DenyReason::ConnectionDenied => "connection_denied",
            DenyReason::RiskNotPermitted => "risk_not_permitted",
            DenyReason::CommandDenied => "command_denied",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    NeedsConsent,
    Deny(DenyReason),
}

impl Policy {
    pub fn decide(&self, request: &PolicyRequest) -> Decision {
        if let Actor::User | Actor::System = request.actor {
            return Decision::Allow;
        }
        if matches!(request.mode, None | Some(Mode::ReadOnly)) && request.risk != Risk::Read {
            return Decision::Deny(DenyReason::RiskNotPermitted);
        }
        if self.deny.contains(request.tool) {
            return Decision::Deny(DenyReason::ToolDenied);
        }
        if !self.allow.is_empty() && !self.allow.contains(request.tool) {
            return Decision::Deny(DenyReason::ToolNotAllowed);
        }
        if let Some(rule) = self.connections.get(request.connection) {
            let listed_out = rule.allow.as_ref().is_some_and(|allow| !allow.contains(request.tool));
            if rule.deny.contains(request.tool) || listed_out {
                return Decision::Deny(DenyReason::ConnectionDenied);
            }
        }
        match request.mode {
            _ if request.tier == Some(Tier::Prod) => Decision::NeedsConsent,
            Some(Mode::Ask) => Decision::NeedsConsent,
            Some(Mode::Auto) if request.risk == Risk::Execute => Decision::NeedsConsent,
            _ => Decision::Allow,
        }
    }

    pub fn timeout_for(&self, requested: Option<Duration>) -> Duration {
        requested.unwrap_or(self.default_timeout).min(self.max_timeout)
    }
}

#[cfg(test)]
mod tests;

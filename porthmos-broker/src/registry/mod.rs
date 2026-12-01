use std::collections::BTreeMap;
use std::sync::Arc;

use porthmos_audit::Actor;

use crate::policy::{Decision, Policy, PolicyRequest};
use crate::tool::Tool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolInfo {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: &'static str,
}

pub struct Registry {
    tools: BTreeMap<&'static str, Arc<dyn Tool>>,
}

impl Registry {
    pub fn empty() -> Registry {
        Registry { tools: BTreeMap::new() }
    }

    pub fn standard() -> Registry {
        let mut registry = Registry::empty();
        crate::tools::register(&mut registry);
        registry
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let replaced = self.tools.insert(tool.name(), tool);
        debug_assert!(replaced.is_none(), "a tool name was registered twice");
    }

    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.get(name)
    }

    pub fn describe(&self, actor: &Actor, policy: &Policy) -> Vec<ToolInfo> {
        self.tools
            .values()
            .filter(|tool| {
                let request = PolicyRequest { actor, tool: tool.name(), risk: tool.risk(), connection: "", tier: None };
                !matches!(policy.decide(&request), Decision::Deny(_))
            })
            .map(|tool| ToolInfo { name: tool.name(), description: tool.description(), schema: tool.schema() })
            .collect()
    }
}

#[cfg(test)]
mod tests;

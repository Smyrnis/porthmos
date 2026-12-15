use std::collections::BTreeMap;
use std::sync::Arc;

use crate::tool::Tool;
use porthmos_ops::{Decision, Mode, Operation, Policy, Subject};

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

    pub fn describe(&self, subject: &Subject, policy: &Policy, mode: Option<Mode>) -> Vec<ToolInfo> {
        self.tools
            .values()
            .filter(|tool| {
                let (tool, risk) = (tool.name(), tool.risk());
                let operation = Operation::new(subject.clone(), tool, "", risk);
                !matches!(policy.decide(&operation, mode), Decision::Deny(_))
            })
            .map(|tool| ToolInfo { name: tool.name(), description: tool.description(), schema: tool.schema() })
            .collect()
    }
}

#[cfg(test)]
mod tests;

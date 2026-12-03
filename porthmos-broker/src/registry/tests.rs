use porthmos_vfs::async_trait;
use serde_json::Value;

use super::*;
use crate::arguments::ArgumentError;
use crate::policy::Risk;
use crate::tool::{ToolContext, ToolError, ToolOutput};

struct FakeTool {
    name: &'static str,
    risk: Risk,
}

#[async_trait]
impl Tool for FakeTool {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        "a fake tool"
    }

    fn risk(&self) -> Risk {
        self.risk
    }

    fn schema(&self) -> &'static str {
        r#"{"type":"object","properties":{},"additionalProperties":false}"#
    }

    fn preview(&self, _arguments: &Value) -> Result<String, ArgumentError> {
        Ok(self.name.to_string())
    }

    async fn call(&self, _context: &ToolContext<'_>, _arguments: &Value) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::default())
    }
}

fn registry(tools: &[(&'static str, Risk)]) -> Registry {
    let mut registry = Registry::empty();
    for (name, risk) in tools {
        registry.register(Arc::new(FakeTool { name, risk: *risk }));
    }
    registry
}

fn agent() -> Actor {
    Actor::Agent("claude".into())
}

fn names(infos: &[ToolInfo]) -> Vec<&'static str> {
    infos.iter().map(|info| info.name).collect()
}

#[test]
fn describe_hides_tools_the_policy_denies() {
    let registry = registry(&[("read_file", Risk::Read), ("run_command", Risk::Execute)]);
    let policy = Policy::default();
    assert_eq!(names(&registry.describe(&agent(), &policy, None)), ["read_file"]);
    assert_eq!(names(&registry.describe(&Actor::User, &policy, None)), ["read_file", "run_command"]);
}

#[test]
fn describe_hides_tools_on_the_agent_deny_list() {
    let registry = registry(&[("read_file", Risk::Read), ("list_dir", Risk::Read)]);
    let policy = Policy { deny: ["list_dir".to_string()].into(), ..Policy::default() };
    assert_eq!(names(&registry.describe(&agent(), &policy, None)), ["read_file"]);
}

#[test]
fn describe_is_sorted_by_name() {
    let registry = registry(&[("zeta", Risk::Read), ("alpha", Risk::Read), ("mid", Risk::Read)]);
    assert_eq!(names(&registry.describe(&Actor::User, &Policy::default(), None)), ["alpha", "mid", "zeta"]);
}

#[test]
fn get_finds_registered_tools_only() {
    let registry = registry(&[("read_file", Risk::Read)]);
    assert_eq!(registry.get("read_file").map(|tool| tool.name()), Some("read_file"));
    assert!(registry.get("missing").is_none());
}

#[test]
fn every_schema_parses_as_json() {
    let registry = registry(&[("read_file", Risk::Read), ("run_command", Risk::Execute)]);
    let infos = registry.describe(&Actor::User, &Policy::default(), None);
    assert_eq!(infos.len(), 2);
    for info in infos {
        assert!(serde_json::from_str::<Value>(info.schema).is_ok(), "{}", info.name);
    }
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "registered twice")]
fn registering_a_tool_name_twice_is_a_bug() {
    registry(&[("read_file", Risk::Read), ("read_file", Risk::Execute)]);
}

#[test]
fn the_standard_registry_registers_every_name_once() {
    let registry = Registry::standard();
    assert_eq!(registry.describe(&Actor::User, &Policy::default(), None).len(), 11);
}

use std::time::Duration;

use porthmos_audit::Actor;

use super::*;

fn agent() -> Actor {
    Actor::Agent("claude".into())
}

fn names(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn decide(policy: &Policy, actor: &Actor, tool: &str, risk: Risk, connection: &str, tier: Option<Tier>) -> Decision {
    policy.decide(&PolicyRequest { actor, tool, risk, connection, tier, mode: None })
}

fn agent_read(policy: &Policy, tool: &str, connection: &str, tier: Option<Tier>) -> Decision {
    decide(policy, &agent(), tool, Risk::Read, connection, tier)
}

#[test]
fn agent_read_tool_on_untiered_connection_is_allowed() {
    assert_eq!(agent_read(&Policy::default(), "list_dir", "web", None), Decision::Allow);
}

#[test]
fn agent_read_tool_on_dev_and_staging_is_allowed() {
    for tier in [Tier::Dev, Tier::Staging] {
        assert_eq!(agent_read(&Policy::default(), "list_dir", "web", Some(tier)), Decision::Allow, "{tier:?}");
    }
}

#[test]
fn agent_read_tool_on_prod_needs_consent() {
    assert_eq!(agent_read(&Policy::default(), "list_dir", "web", Some(Tier::Prod)), Decision::NeedsConsent);
}

#[test]
fn deny_list_beats_allow_list() {
    let policy = Policy { allow: names(&["list_dir"]), deny: names(&["list_dir"]), ..Policy::default() };
    assert_eq!(agent_read(&policy, "list_dir", "web", None), Decision::Deny(DenyReason::ToolDenied));
}

#[test]
fn tool_outside_a_non_empty_allow_list_is_not_allowed() {
    let policy = Policy { allow: names(&["list_dir"]), ..Policy::default() };
    assert_eq!(agent_read(&policy, "list_dir", "web", None), Decision::Allow);
    assert_eq!(agent_read(&policy, "read_file", "web", None), Decision::Deny(DenyReason::ToolNotAllowed));
}

#[test]
fn connection_deny_blocks_that_connection_only() {
    let mut policy = Policy::default();
    policy.connections.insert("db".into(), ConnectionRule { allow: None, deny: names(&["read_file"]) });
    assert_eq!(agent_read(&policy, "read_file", "db", None), Decision::Deny(DenyReason::ConnectionDenied));
    assert_eq!(agent_read(&policy, "list_dir", "db", None), Decision::Allow);
    assert_eq!(agent_read(&policy, "read_file", "web", None), Decision::Allow);
}

#[test]
fn connection_allow_list_blocks_other_tools_on_that_connection() {
    let mut policy = Policy::default();
    policy.connections.insert("db".into(), ConnectionRule { allow: Some(names(&["list_dir"])), deny: BTreeSet::new() });
    assert_eq!(agent_read(&policy, "list_dir", "db", None), Decision::Allow);
    assert_eq!(agent_read(&policy, "read_file", "db", None), Decision::Deny(DenyReason::ConnectionDenied));
    assert_eq!(agent_read(&policy, "read_file", "web", None), Decision::Allow);
}

#[test]
fn agent_execute_risk_is_never_permitted() {
    for tier in [None, Some(Tier::Dev), Some(Tier::Staging), Some(Tier::Prod)] {
        assert_eq!(
            decide(&Policy::default(), &agent(), "run_command", Risk::Execute, "web", tier),
            Decision::Deny(DenyReason::RiskNotPermitted),
            "{tier:?}"
        );
    }
}

#[test]
fn user_and_system_actors_are_always_allowed_even_on_prod_and_for_execute_risk() {
    let mut policy = Policy { allow: names(&["list_dir"]), deny: names(&["run_command"]), ..Policy::default() };
    policy
        .connections
        .insert("db".into(), ConnectionRule { allow: Some(BTreeSet::new()), deny: names(&["run_command"]) });
    for actor in [Actor::User, Actor::System] {
        for risk in [Risk::Read, Risk::Execute] {
            assert_eq!(
                decide(&policy, &actor, "run_command", risk, "db", Some(Tier::Prod)),
                Decision::Allow,
                "{actor:?} {risk:?}"
            );
        }
    }
}

#[test]
fn timeout_defaults_to_30_seconds_and_is_clamped_to_120() {
    let policy = Policy::default();
    assert_eq!(policy.timeout_for(None), Duration::from_secs(30));
    assert_eq!(policy.timeout_for(Some(Duration::from_secs(600))), Duration::from_secs(120));
}

#[test]
fn a_shorter_requested_timeout_is_kept() {
    assert_eq!(Policy::default().timeout_for(Some(Duration::from_secs(5))), Duration::from_secs(5));
}

#[test]
fn default_policy_has_empty_lists_and_one_mebibyte_output_cap() {
    let policy = Policy::default();
    assert!(policy.allow.is_empty() && policy.deny.is_empty() && policy.connections.is_empty());
    assert_eq!(policy.output_cap, 1024 * 1024);
}

#[test]
fn a_denied_tool_on_a_prod_connection_is_denied_not_offered_for_consent() {
    let policy = Policy { deny: names(&["read_file"]), ..Policy::default() };
    assert_eq!(agent_read(&policy, "read_file", "db", Some(Tier::Prod)), Decision::Deny(DenyReason::ToolDenied));
    let mut by_connection = Policy::default();
    by_connection.connections.insert("db".into(), ConnectionRule { allow: None, deny: names(&["read_file"]) });
    assert_eq!(
        agent_read(&by_connection, "read_file", "db", Some(Tier::Prod)),
        Decision::Deny(DenyReason::ConnectionDenied)
    );
}

#[test]
fn an_empty_connection_allow_list_denies_every_tool_to_an_agent_on_that_connection() {
    let mut policy = Policy::default();
    policy.connections.insert("db".into(), ConnectionRule { allow: Some(BTreeSet::new()), deny: BTreeSet::new() });
    for tool in ["read_file", "list_dir", "get_server_info"] {
        assert_eq!(agent_read(&policy, tool, "db", None), Decision::Deny(DenyReason::ConnectionDenied), "{tool}");
    }
}

#[test]
fn a_rule_for_another_connection_does_not_apply() {
    let mut policy = Policy::default();
    policy
        .connections
        .insert("db".into(), ConnectionRule { allow: Some(BTreeSet::new()), deny: names(&["read_file"]) });
    assert_eq!(agent_read(&policy, "read_file", "web", None), Decision::Allow);
    assert_eq!(agent_read(&policy, "read_file", "web", Some(Tier::Prod)), Decision::NeedsConsent);
}

#[test]
fn deny_reasons_have_stable_lowercase_names() {
    let names = [
        (DenyReason::ToolDenied, "tool_denied"),
        (DenyReason::ToolNotAllowed, "tool_not_allowed"),
        (DenyReason::ConnectionDenied, "connection_denied"),
        (DenyReason::RiskNotPermitted, "risk_not_permitted"),
    ];
    for (reason, name) in names {
        assert_eq!(reason.as_str(), name);
    }
}

fn decide_in(mode: Option<Mode>, risk: Risk, tier: Option<Tier>) -> Decision {
    let actor = agent();
    Policy::default().decide(&PolicyRequest { actor: &actor, tool: "tool", risk, connection: "web", tier, mode })
}

#[test]
fn the_decision_table() {
    use Decision::{Allow, Deny, NeedsConsent};
    let rows = [
        (Some(Mode::Ask), NeedsConsent, NeedsConsent),
        (Some(Mode::Auto), Allow, NeedsConsent),
        (Some(Mode::Allow), Allow, Allow),
        (None, Allow, Deny(DenyReason::RiskNotPermitted)),
    ];
    for (mode, read, execute) in rows {
        for tier in [None, Some(Tier::Dev), Some(Tier::Staging)] {
            assert_eq!(decide_in(mode, Risk::Read, tier), read, "{mode:?} read {tier:?}");
            assert_eq!(decide_in(mode, Risk::Execute, tier), execute, "{mode:?} execute {tier:?}");
        }
        let on_prod = if mode.is_some() { NeedsConsent } else { Deny(DenyReason::RiskNotPermitted) };
        assert_eq!(decide_in(mode, Risk::Read, Some(Tier::Prod)), NeedsConsent, "{mode:?} read prod");
        assert_eq!(decide_in(mode, Risk::Execute, Some(Tier::Prod)), on_prod, "{mode:?} execute prod");
    }
}

#[test]
fn a_new_conversation_mode_is_auto() {
    assert_eq!(Mode::default(), Mode::Auto);
}

#[test]
fn the_lists_come_before_the_mode() {
    let actor = agent();
    let policy = Policy { deny: names(&["run_command"]), ..Policy::default() };
    let request = PolicyRequest {
        actor: &actor,
        tool: "run_command",
        risk: Risk::Execute,
        connection: "web",
        tier: None,
        mode: Some(Mode::Allow),
    };
    assert_eq!(policy.decide(&request), Decision::Deny(DenyReason::ToolDenied));
}

#[test]
fn read_only_mode_refuses_every_change_and_asks_for_nothing_else_than_ask_does() {
    for tier in [None, Some(Tier::Dev), Some(Tier::Prod)] {
        assert_eq!(decide_in(Some(Mode::ReadOnly), Risk::Execute, tier), Decision::Deny(DenyReason::RiskNotPermitted));
    }
    assert_eq!(decide_in(Some(Mode::ReadOnly), Risk::Read, None), Decision::Allow);
    assert_eq!(decide_in(Some(Mode::ReadOnly), Risk::Read, Some(Tier::Prod)), Decision::NeedsConsent);
}

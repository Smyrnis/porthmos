use porthmos_broker::{CommandRules, Mode};

use super::*;

#[test]
fn a_policy_only_ever_makes_the_mode_stricter() {
    assert_eq!(stricter(Mode::Allow, Mode::Auto), Mode::Auto);
    assert_eq!(stricter(Mode::Ask, Mode::Allow), Mode::Ask);
    assert_eq!(stricter(Mode::Auto, Mode::Auto), Mode::Auto);
}

#[test]
fn a_named_policy_that_is_gone_falls_back_to_always_ask() {
    let policies =
        AgentPolicies::from([("web".to_string(), AgentPolicy { mode: Mode::Auto, rules: CommandRules::default() })]);

    assert_eq!(mode_ceiling(&policies, None), Mode::Allow);
    assert_eq!(mode_ceiling(&policies, Some("web")), Mode::Auto);
    assert_eq!(mode_ceiling(&policies, Some("Web")), Mode::Ask);
    assert_eq!(mode_ceiling(&AgentPolicies::new(), Some("web")), Mode::Ask);
}

#[test]
fn policy_names_are_trimmed_short_and_printable() {
    assert_eq!(policy_name("  Web servers ").as_deref(), Some("Web servers"));
    assert_eq!(policy_name("   "), None);
    assert_eq!(policy_name("a\nb"), None);
    assert_eq!(policy_name(&"x".repeat(41)), None);
}

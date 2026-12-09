use std::collections::BTreeMap;

use porthmos_broker::{CommandRules, Mode};

pub const MAX_POLICY_NAME_CHARS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPolicy {
    pub mode: Mode,
    pub rules: CommandRules,
}

pub type AgentPolicies = BTreeMap<String, AgentPolicy>;

pub fn policy_name(text: &str) -> Option<String> {
    let name = text.trim();
    let fits = !name.is_empty() && name.chars().count() <= MAX_POLICY_NAME_CHARS;
    (fits && !name.chars().any(char::is_control)).then(|| name.to_string())
}

pub fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::ReadOnly => "read-only",
        Mode::Ask => "ask",
        Mode::Auto => "auto",
        Mode::Allow => "allow",
    }
}

pub fn parse_mode(text: &str) -> Option<Mode> {
    [Mode::ReadOnly, Mode::Ask, Mode::Auto, Mode::Allow]
        .into_iter()
        .find(|mode| mode_word(*mode) == text.trim().to_lowercase())
}

fn looseness(mode: Mode) -> u8 {
    match mode {
        Mode::ReadOnly => 0,
        Mode::Ask => 1,
        Mode::Auto => 2,
        Mode::Allow => 3,
    }
}

pub fn stricter(first: Mode, second: Mode) -> Mode {
    if looseness(first) <= looseness(second) { first } else { second }
}

pub fn mode_ceiling(policies: &AgentPolicies, assigned: Option<&str>) -> Mode {
    match assigned {
        None => Mode::Allow,
        Some(name) => policies.get(name).map_or(Mode::Ask, |policy| policy.mode),
    }
}

#[cfg(test)]
mod tests;

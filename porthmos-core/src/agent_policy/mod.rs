use std::collections::BTreeMap;

use porthmos_broker::{Grant, Mode};
pub use porthmos_broker::{Grant as AgentPolicy, mode_word, parse_mode, stricter};

pub const MAX_POLICY_NAME_CHARS: usize = 40;

pub type AgentPolicies = BTreeMap<String, Grant>;

pub fn policy_name(text: &str) -> Option<String> {
    let name = text.trim();
    let fits = !name.is_empty() && name.chars().count() <= MAX_POLICY_NAME_CHARS;
    (fits && !name.chars().any(char::is_control)).then(|| name.to_string())
}

pub fn mode_ceiling(policies: &AgentPolicies, assigned: Option<&str>) -> Mode {
    match assigned {
        None => Mode::Allow,
        Some(name) => policies.get(name).map_or(Mode::Ask, |policy| policy.mode),
    }
}

#[cfg(test)]
mod tests;

use porthmos_audit::Actor;
use porthmos_redact::redact_text;

const MAX_LABEL_BYTES: usize = 64;
const HIDDEN_LABEL: &str = "(hidden)";
const AGENT_ROLE: &str = "assistant";

pub(super) fn label(name: &str) -> String {
    let plain =
        (1..=MAX_LABEL_BYTES).contains(&name.len()) && name.chars().all(|character| character.is_ascii_graphic());
    if plain && redact_text(name).total == 0 { name.to_string() } else { HIDDEN_LABEL.to_string() }
}

pub(super) fn agent() -> Actor {
    Actor::Agent(AGENT_ROLE.to_string())
}

#[cfg(test)]
mod tests;

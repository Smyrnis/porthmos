use porthmos_audit::Actor;
use porthmos_broker::{OWNER_ROLE, Subject};
use porthmos_redact::redact_text;

const MAX_LABEL_BYTES: usize = 64;
const HIDDEN_LABEL: &str = "(hidden)";
const AGENT_ROLE: &str = "assistant";

pub(super) fn label(name: &str) -> String {
    let plain =
        (1..=MAX_LABEL_BYTES).contains(&name.len()) && name.chars().all(|character| character.is_ascii_graphic());
    if plain && redact_text(name).total == 0 { name.to_string() } else { HIDDEN_LABEL.to_string() }
}

// Who the broker sees: the desktop has one owner, and the assistant acts with the owner's role. The chat mode and
// the agent policy already hold it stricter (mode_ceiling), so the role does not loosen anything.
pub(super) fn agent_subject() -> Subject {
    Subject::agent(AGENT_ROLE).with_roles([OWNER_ROLE])
}

pub(super) fn agent() -> Actor {
    Actor::Agent(AGENT_ROLE.to_string())
}

#[cfg(test)]
mod tests;

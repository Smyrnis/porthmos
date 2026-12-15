//! What every feature needs and no feature owns. It depends on no other Porthmos crate and not on `iced`.

pub mod message;
mod severity;
pub mod tasks;

pub use message::Message;
pub use severity::Severity;

pub type SessionId = u64;

/// Which preview a task serves. It sits here only because `tasks::Scope` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewSlot {
    Tool,
    Pane,
}

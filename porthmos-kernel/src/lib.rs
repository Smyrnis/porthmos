//! What every feature needs and no feature owns. It depends on no other Porthmos crate and not on `iced`.

pub mod message;
mod severity;

pub use message::Message;
pub use severity::Severity;

pub type SessionId = u64;

mod files;
mod glob;
mod text;

pub use files::{PathRules, Redaction, WithheldReason, redact_bytes, redact_file};
pub use text::{MAX_INPUT_BYTES, Redacted, redact_prose, redact_text};

use std::fmt;

use porthmos_audit::{AuditLog, Entry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkError;

impl fmt::Display for SinkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the audit log could not be written")
    }
}

impl std::error::Error for SinkError {}

pub trait AuditSink: Send + Sync {
    fn append(&self, entry: Entry) -> Result<(), SinkError>;
}

impl AuditSink for AuditLog {
    fn append(&self, entry: Entry) -> Result<(), SinkError> {
        AuditLog::append(self, entry).map(|_| ()).map_err(|_| SinkError)
    }
}

#[cfg(test)]
mod tests;

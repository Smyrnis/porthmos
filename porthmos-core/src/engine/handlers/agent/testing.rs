use std::sync::{Arc, Mutex, PoisonError};

use porthmos_audit::{Entry, Outcome};
use porthmos_broker::{AuditSink, SinkError};

#[derive(Default)]
pub(super) struct RecordingSink {
    entries: Mutex<Vec<Entry>>,
    failing: Mutex<Vec<Outcome>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl RecordingSink {
    pub(super) fn with_log(log: Arc<Mutex<Vec<String>>>) -> Self {
        Self { log, ..Self::default() }
    }

    pub(super) fn fail_on(&self, outcome: Outcome) {
        self.failing.lock().unwrap_or_else(PoisonError::into_inner).push(outcome);
    }

    pub(super) fn entries(&self) -> Vec<Entry> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(super) fn log(&self) -> Vec<String> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl AuditSink for RecordingSink {
    fn append(&self, entry: Entry) -> Result<(), SinkError> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).push(format!("audit:{:?}", entry.outcome));
        if self.failing.lock().unwrap_or_else(PoisonError::into_inner).contains(&entry.outcome) {
            return Err(SinkError);
        }
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).push(entry);
        Ok(())
    }
}

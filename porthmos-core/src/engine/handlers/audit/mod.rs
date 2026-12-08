use porthmos_audit::{AuditLog, Verdict, read, verify};
use porthmos_redact::PathRules;

use super::super::{AuditStatus, Engine, Internal};
use crate::{Severity, i18n, tasks::Scope};

const AUDIT_SHOWN: usize = 1000;

impl Engine {
    pub(crate) fn open_audit(&mut self) {
        match AuditLog::open(&self.host.paths.audit_file(), self.host.clock) {
            Ok(log) => self.audit = Some(log),
            Err(error) => {
                self.audit = None;
                self.report(Severity::Warning, i18n::text_with("audit.open_failed", &[("error", &error.to_string())]));
            }
        }
        self.tool_run.use_audit(self.audit.clone());
    }

    pub(crate) fn verify_audit(&self) {
        let internal = self.internal.clone();
        let path = self.audit.as_ref().map(|log| log.path().to_path_buf());
        self.tasks.spawn("verify-audit", Scope::Background, move |_| async move {
            let status = match path {
                Some(path) => match tokio::task::spawn_blocking(move || verify(&path)).await {
                    Ok(Ok(verdict)) => status_of(verdict),
                    _ => AuditStatus::Unavailable,
                },
                None => AuditStatus::Unavailable,
            };
            let _ = internal.send(Internal::AuditVerified(status));
        });
    }

    pub(crate) fn read_audit(&self) {
        let internal = self.internal.clone();
        let path = self.host.paths.audit_file();
        self.tasks.spawn("read-audit", Scope::Background, move |_| async move {
            let (records, status) = match tokio::task::spawn_blocking(move || read(&path, AUDIT_SHOWN)).await {
                Ok(Ok((records, verdict))) => (records, status_of(verdict)),
                _ => (Vec::new(), AuditStatus::Unavailable),
            };
            let _ = internal.send(Internal::AuditRead { records, status });
        });
    }

    pub(crate) fn path_rules_for(&self, connection: &str) -> PathRules {
        let mut globs = self.redaction.never_send_paths.clone();
        if let Some(extra) = self.redaction.hosts.get(connection) {
            globs.extend(extra.iter().cloned());
        }
        PathRules::new(&globs)
    }
}

fn status_of(verdict: Verdict) -> AuditStatus {
    match verdict {
        Verdict::Intact { records } => AuditStatus::Intact { records },
        Verdict::Recovered { records, faults } => AuditStatus::Recovered { records, faults },
        Verdict::Broken { at_line, reason } => AuditStatus::Broken { at_line, reason },
    }
}

#[cfg(test)]
mod tests;

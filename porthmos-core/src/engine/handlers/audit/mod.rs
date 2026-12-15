use porthmos_audit::{Actor, AuditLog, Entry, MAX_SUMMARY_CHARS, Outcome, Verdict, read};
use porthmos_monitor::hides_or_reorders_text;
use porthmos_redact::{PathRules, redact_text};
use porthmos_vfs::CommandOutput;

use super::super::{AuditStatus, Engine, Event, Internal, Location, SessionId};
use crate::{
    EnvironmentTier, Message, Severity,
    config::file_edit::{self, Edit},
    engine::Reporter,
    i18n,
    tasks::Scope,
};

const AUDIT_SHOWN: usize = 1000;

#[derive(Clone)]
pub(crate) struct OwnerTrail {
    log: Option<AuditLog>,
    reporter: Reporter,
    connection: String,
    environment: String,
}

impl OwnerTrail {
    pub(crate) fn record(&self, action: &str, outcome: Outcome, summary: &str) {
        let entry = Entry {
            actor: Actor::User,
            action: action.to_string(),
            connection: self.connection.clone(),
            environment: self.environment.clone(),
            outcome,
            summary: safe_summary(summary),
            duration_ms: 0,
            output_bytes: 0,
            redactions: 0,
        };
        if self.log.as_ref().is_some_and(|log| log.append(entry).is_err()) {
            self.reporter.report(Severity::Warning, Message::new(i18n::text("audit.owner_write_failed")));
        }
    }

    pub(crate) fn result<T, E>(&self, action: &str, summary: &str, result: &Result<T, E>) {
        let outcome = if result.is_ok() { Outcome::Ok } else { Outcome::Failed };
        self.record(action, outcome, summary);
    }

    pub(crate) fn command(&self, action: &str, command: &str, result: &Result<CommandOutput, String>) {
        let succeeded = matches!(result, Ok(output) if output.status == Some(0));
        self.record(action, if succeeded { Outcome::Ok } else { Outcome::Failed }, command);
    }
}

fn safe_summary(text: &str) -> String {
    redact_text(text)
        .text
        .chars()
        .map(|character| if character.is_control() || hides_or_reorders_text(character) { ' ' } else { character })
        .take(MAX_SUMMARY_CHARS)
        .collect()
}

impl Engine {
    pub(crate) fn trail(&self, connection: String) -> OwnerTrail {
        let environment = self
            .connection_entry(&connection)
            .and_then(|entry| entry.environment.as_deref().and_then(EnvironmentTier::parse))
            .map(|tier| tier.as_str().to_string())
            .unwrap_or_default();
        OwnerTrail { log: self.audit.clone(), reporter: self.reporter.clone(), connection, environment }
    }

    pub(crate) fn trail_of(&self, session: SessionId) -> OwnerTrail {
        let mut trail = self.trail(self.session_name(session));
        if let Some(parent) = self.book.container_sessions.get(&session) {
            trail.environment = self.trail(self.session_name(*parent)).environment;
        }
        trail
    }

    pub(crate) fn trail_at(&self, location: Location) -> Option<OwnerTrail> {
        match location {
            Location::Local => None,
            Location::Session(session) => Some(self.trail_of(session)),
        }
    }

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
                Some(path) => match tokio::task::spawn_blocking(move || read(&path, 0)).await {
                    Ok(Ok((_, verdict))) => status_of(verdict),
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

    pub(crate) fn redaction_renamed(&mut self, old: &str, new: &str) {
        let Some(paths) = self.redaction.hosts.remove(old) else {
            return;
        };
        let kept = self.redaction.hosts.entry(new.to_string()).or_default();
        kept.extend(paths);
        kept.sort();
        kept.dedup();
        let edit = Edit::SetRedaction(self.redaction.clone());
        if let Err(error) = file_edit::save(&self.host.paths.config_file(), &edit) {
            self.report(Severity::Error, error);
        }
        self.emit(Event::RedactionChanged(self.redaction.clone()));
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

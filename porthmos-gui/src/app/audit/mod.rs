use iced::Task;
use porthmos_core::{AuditActor, AuditOutcome, AuditRecord, AuditStatus, Command};

use super::{App, Message};
use crate::workspace::Workspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditSide {
    You,
    Agent,
}

impl AuditSide {
    pub fn did(self, actor: &AuditActor) -> bool {
        match self {
            AuditSide::You => matches!(actor, AuditActor::User),
            AuditSide::Agent => matches!(actor, AuditActor::Agent(_)),
        }
    }
}

#[derive(Default)]
pub struct AuditState {
    pub status: Option<AuditStatus>,
    pub records: Vec<AuditRecord>,
    pub connection: Option<String>,
    pub actor: Option<AuditSide>,
    pub outcome: Option<AuditOutcome>,
    /// Show every row, instead of folding a call's asked and approved rows into the row that ends it.
    pub every_step: bool,
    pub loading: bool,
}

impl AuditState {
    pub fn connections(&self) -> Vec<String> {
        let mut names: Vec<String> =
            self.records.iter().map(|record| record.connection.clone()).filter(|name| !name.is_empty()).collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn shown(&self) -> impl Iterator<Item = &AuditRecord> {
        let chosen = self.connection.as_deref();
        let (actor, outcome) = (self.actor, self.outcome);
        let folded: std::collections::HashSet<u64> =
            if !self.every_step { self.finished_steps() } else { Default::default() };
        self.records
            .iter()
            .filter(move |record| !folded.contains(&record.seq))
            .filter(move |record| chosen.is_none_or(|name| record.connection == name))
            .filter(move |record| actor.is_none_or(|side| side.did(&record.actor)))
            .filter(move |record| outcome.is_none_or(|wanted| record.outcome == wanted))
    }

    // The asked and approved rows that a later row of the same call already answers.
    fn finished_steps(&self) -> std::collections::HashSet<u64> {
        let by_seq: std::collections::HashMap<u64, &AuditRecord> =
            self.records.iter().map(|record| (record.seq, record)).collect();
        let same_call = |first: &AuditRecord, later: &AuditRecord| {
            first.action == later.action && first.connection == later.connection && first.actor == later.actor
        };
        let ended = |outcome: AuditOutcome| !matches!(outcome, AuditOutcome::Requested | AuditOutcome::Approved);
        self.records
            .iter()
            .filter(|record| matches!(record.outcome, AuditOutcome::Requested | AuditOutcome::Approved))
            .filter(|record| {
                (1..=2).any(|ahead| {
                    by_seq.get(&(record.seq + ahead)).is_some_and(|later| {
                        same_call(record, later)
                            && (ended(later.outcome)
                                || record.outcome == AuditOutcome::Requested && later.outcome == AuditOutcome::Approved)
                    })
                })
            })
            .map(|record| record.seq)
            .collect()
    }

    /// The rows on screen as tab-separated text, for a ticket or a spreadsheet.
    pub fn shown_text(&self) -> String {
        self.shown()
            .map(|record| {
                let [when, who, place, action] = crate::view::audit::columns(record);
                let result = crate::view::audit::outcome_text(record.outcome);
                format!("{when}\t{who}\t{place}\t{action}\t{result}\t{}", record.summary)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl App {
    pub fn audit(&self) -> &AuditState {
        &self.audit_state
    }

    pub(in crate::app) fn show_audit(&mut self) {
        self.show_view(Workspace::Audit);
        self.read_audit();
    }

    pub(in crate::app) fn read_audit(&mut self) {
        self.audit_state.loading = true;
        self.core.send(Command::ReadAudit);
    }

    pub(in crate::app) fn choose_audit_connection(&mut self, connection: Option<String>) {
        self.audit_state.connection = connection;
    }

    pub(in crate::app) fn choose_audit_actor(&mut self, actor: Option<AuditSide>) {
        self.audit_state.actor = actor;
    }

    pub(in crate::app) fn toggle_audit_folding(&mut self) {
        self.audit_state.every_step = !self.audit_state.every_step;
    }

    pub(in crate::app) fn choose_audit_outcome(&mut self, outcome: Option<AuditOutcome>) {
        self.audit_state.outcome = outcome;
    }

    pub(in crate::app) fn audit_copy(&self) -> Task<Message> {
        let text = self.audit_state.shown_text();
        if text.is_empty() { Task::none() } else { iced::clipboard::write(text) }
    }

    pub(in crate::app) fn audit_arrived(&mut self, records: Vec<AuditRecord>, status: AuditStatus) {
        self.audit_state.records = records;
        self.audit_state.status = Some(status);
        self.audit_state.loading = false;
    }
}

#[cfg(test)]
pub(crate) mod tests;

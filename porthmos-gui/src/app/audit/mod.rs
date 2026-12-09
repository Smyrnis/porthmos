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
        self.records
            .iter()
            .filter(move |record| chosen.is_none_or(|name| record.connection == name))
            .filter(move |record| actor.is_none_or(|side| side.did(&record.actor)))
            .filter(move |record| outcome.is_none_or(|wanted| record.outcome == wanted))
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

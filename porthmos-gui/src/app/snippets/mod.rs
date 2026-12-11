use std::path::PathBuf;

use iced::Task;
use porthmos_core::i18n::label as tr;
use porthmos_core::{Command, ConnectionState, RunId, SessionId, Severity, Snippet, SnippetOutcome};

use super::{App, Message};
use crate::drawer::{DrawerView, TerminalSource};
use crate::modal::Modal;
use crate::snippet_form::{DraftChange, SnippetDraft};
use crate::snippets_view::{RunDialog, RunView, SnippetsState, TargetInfo, TargetMode};
use crate::workspace::Workspace;

const EXPORT_NAME: &str = "porthmos-snippets.toml";

async fn pick_import_file() -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("TOML", &["toml"]).add_filter("All files", &["*"]);
    dialog.pick_file().await.map(|handle| handle.path().to_path_buf())
}

async fn pick_export_file() -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new().set_file_name(EXPORT_NAME);
    dialog.save_file().await.map(|handle| handle.path().to_path_buf())
}

#[derive(Default)]
pub(in crate::app) struct SnippetFeed {
    pub state: SnippetsState,
    next_run: RunId,
    pending_send: Option<(SessionId, Vec<u8>)>,
}

impl App {
    pub fn snippets(&self) -> &SnippetsState {
        &self.snippet_feed.state
    }

    pub(in crate::app) fn snippets_arrived(&mut self, rows: Vec<Snippet>) {
        self.snippet_feed.state.apply_list(rows);
    }

    pub(in crate::app) fn snippet_outcome_arrived(&mut self, run: RunId, connection: &str, outcome: SnippetOutcome) {
        self.snippet_feed.state.apply_outcome(run, connection, outcome);
    }

    pub(in crate::app) fn show_snippets(&mut self) {
        self.show_view(Workspace::Snippets);
    }

    pub(in crate::app) fn snippet_import_requested(&mut self) -> Task<Message> {
        self.show_snippets();
        Task::perform(pick_import_file(), Message::SnippetImportPicked)
    }

    pub(in crate::app) fn snippet_export_requested(&mut self) -> Task<Message> {
        self.show_snippets();
        if self.snippet_feed.state.rows.is_empty() {
            return Task::none();
        }
        Task::perform(pick_export_file(), Message::SnippetExportPicked)
    }

    pub(in crate::app) fn snippet_import_picked(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.core.send(Command::ImportSnippets { path });
        }
    }

    pub(in crate::app) fn snippet_export_picked(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.core.send(Command::ExportSnippets { path });
        }
    }

    pub(in crate::app) fn snippet_form_requested(&mut self, original: Option<String>) {
        let draft = match original {
            Some(name) => match self.snippet_feed.state.rows.iter().find(|snippet| snippet.name == name) {
                Some(snippet) => SnippetDraft::from_snippet(snippet),
                None => return,
            },
            None => SnippetDraft::default(),
        };
        self.show_snippets();
        self.modals.push(Modal::Snippet { draft: Box::new(draft), problem: None });
    }

    pub(in crate::app) fn snippet_draft_changed(&mut self, change: DraftChange) {
        if let Some(Modal::Snippet { draft, problem }) = self.modals.front_mut() {
            *problem = None;
            draft.apply(change);
        }
    }

    pub(in crate::app) fn snippet_form_rejected(&mut self) -> bool {
        let Some(Modal::Snippet { draft, problem }) = self.modals.front_mut() else {
            return false;
        };
        match draft.to_snippet() {
            Ok(_) => false,
            Err(found) => {
                *problem = Some(found);
                true
            }
        }
    }

    pub(in crate::app) fn save_snippet_draft(&mut self, draft: &SnippetDraft) {
        if let Ok(snippet) = draft.to_snippet() {
            self.core.send(Command::SaveSnippet { original: draft.original.clone(), snippet: Box::new(snippet) });
        }
    }

    pub(in crate::app) fn snippet_targets(&self) -> Vec<TargetInfo> {
        self.manager
            .entries()
            .iter()
            .filter(|entry| !entry.source.is_orphan_labels())
            .map(|entry| TargetInfo {
                name: entry.name.clone(),
                connected: self.connection_states.get(&entry.name) == Some(&ConnectionState::Connected),
                runs_commands: porthmos_core::snippet_protocol_runs_commands(&entry.protocol),
            })
            .collect()
    }

    pub(in crate::app) fn snippet_run_requested(&mut self, name: &str) {
        let Some(snippet) = self.snippet_feed.state.rows.iter().find(|snippet| snippet.name == name).cloned() else {
            return;
        };
        let targets = self.snippet_targets();
        if targets.is_empty() {
            return self.push_notice(Severity::Warning, tr("Save a connection first"));
        }
        let choice = self.snippet_feed.state.choice_for(name);
        self.modals.push(Modal::SnippetRun(Box::new(RunDialog::new(snippet, choice, targets))));
    }

    fn run_dialog(&mut self) -> Option<&mut RunDialog> {
        match self.modals.front_mut() {
            Some(Modal::SnippetRun(dialog)) => Some(dialog),
            _ => None,
        }
    }

    pub(in crate::app) fn snippet_value_changed(&mut self, name: &str, value: String) {
        if let Some(dialog) = self.run_dialog() {
            dialog.prompt.set(name, value);
        }
    }

    pub(in crate::app) fn snippet_target_mode_changed(&mut self, mode: TargetMode) {
        if let Some(dialog) = self.run_dialog() {
            dialog.set_mode(mode);
        }
    }

    pub(in crate::app) fn snippet_target_toggled(&mut self, name: &str) {
        if let Some(dialog) = self.run_dialog() {
            dialog.toggle(name);
        }
    }

    pub(in crate::app) fn snippet_picker_toggled(&mut self) {
        if let Some(dialog) = self.run_dialog() {
            dialog.picker_open = !dialog.picker_open;
        }
    }

    pub(in crate::app) fn snippet_run_rejected(&mut self) -> bool {
        self.run_dialog().is_some_and(|dialog| dialog.blocked().is_some() || dialog.command().is_err())
    }

    pub(in crate::app) fn start_snippet_run(&mut self, dialog: RunDialog) {
        let Ok(command) = dialog.command() else {
            return;
        };
        let connections = dialog.chosen();
        self.snippet_feed.next_run += 1;
        let run = self.snippet_feed.next_run;
        let name = dialog.snippet.name.clone();
        self.snippet_feed.state.last_targets.insert(name.clone(), dialog.choice);
        self.snippet_feed.state.start_run(RunView::new(run, &name, &command, &connections));
        self.show_snippets();
        self.core.send(Command::RunSnippet { run, command, connections });
    }

    pub(in crate::app) fn snippet_send_requested(&mut self) {
        let Some(dialog) = self.run_dialog() else {
            return;
        };
        let (Some(target), Ok(command)) = (dialog.send_target(), dialog.command()) else {
            return;
        };
        if dialog.blocked().is_some() {
            return;
        }
        if command.chars().any(char::is_control) {
            return self.push_notice(Severity::Warning, porthmos_core::i18n::text("gui.snippets.send_multiline"));
        }
        self.modals.pop();
        self.type_into_terminal(&target, command.into_bytes());
    }

    fn type_into_terminal(&mut self, connection: &str, bytes: Vec<u8>) {
        let Some(session) = self.sessions.by_name(connection).map(|session| session.id) else {
            return self.push_notice(Severity::Warning, tr("Connect to a server first"));
        };
        self.keep_bottom_panel_on_screen();
        self.drawer.view = DrawerView::Terminals;
        self.drawer.open = true;
        self.drawer.focused = true;
        let existing = self
            .drawer
            .panes
            .iter()
            .find(|pane| pane.source == TerminalSource::Remote(session) && pane.session.is_some())
            .map(|pane| (pane.id, pane.session.clone()));
        if let Some((id, Some(terminal))) = existing {
            terminal.write(bytes);
            if let Some(position) = self.drawer.tab_index_of(id) {
                self.drawer.active = position;
            }
            return;
        }
        self.snippet_feed.pending_send = Some((session, bytes));
        self.open_embedded_terminal(TerminalSource::Remote(session));
    }

    pub(in crate::app) fn deliver_pending_snippet_text(
        &mut self, source: TerminalSource, terminal: &porthmos_term::TerminalSession,
    ) {
        let TerminalSource::Remote(session) = source else {
            return;
        };
        if self.snippet_feed.pending_send.as_ref().is_some_and(|(wanted, _)| *wanted == session)
            && let Some((_, bytes)) = self.snippet_feed.pending_send.take()
        {
            terminal.write(bytes);
        }
    }

    pub(in crate::app) fn snippet_run_cancelled(&mut self, connection: Option<String>) {
        if let Some(view) = &self.snippet_feed.state.run {
            self.core.send(Command::CancelSnippetRun { run: view.run, connection });
        }
    }

    pub(in crate::app) fn snippet_compare_toggled(&mut self) {
        if let Some(run) = self.snippet_feed.state.run.as_mut() {
            run.comparing = !run.comparing;
        }
    }

    pub(in crate::app) fn snippet_row_toggled(&mut self, name: &str) {
        if let Some(view) = self.snippet_feed.state.run.as_mut() {
            view.toggle(name);
        }
    }

    pub(in crate::app) fn snippet_copy_all(&mut self) -> Task<Message> {
        match &self.snippet_feed.state.run {
            Some(view) => iced::clipboard::write(view.copy_all()),
            None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests;

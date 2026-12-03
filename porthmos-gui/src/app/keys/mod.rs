use iced::Task;
use porthmos_core::i18n;
use porthmos_core::{AuthorizedEntry, Command, Message as CoreMessage, Passphrase, Severity};

use super::{App, Message};
use crate::keys_view::{DraftChange, ImportChange, ImportDraft, InstallDialog, KeyDraft, KeysState};
use crate::modal::Modal;
use crate::workspace::Workspace;

async fn pick_key_file() -> Option<std::path::PathBuf> {
    let start = std::env::home_dir().map(|home| home.join(".ssh")).filter(|path| path.is_dir());
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    dialog.pick_file().await.map(|handle| handle.path().to_path_buf())
}

#[derive(Default)]
pub(in crate::app) struct KeyFeed {
    pub state: KeysState,
}

impl App {
    pub fn keys(&self) -> &KeysState {
        &self.key_feed.state
    }

    pub(in crate::app) fn keys_arrived(&mut self, keys: Vec<porthmos_core::LocalKey>) {
        self.key_feed.state.apply_keys(keys);
    }

    pub(in crate::app) fn key_generated(&mut self, name: &str, fingerprint: &str) {
        self.key_feed.state.finish_generating();
        let shown = i18n::text_with("gui.keys.created", &[("name", name), ("fingerprint", fingerprint)]);
        self.push_notice(Severity::Info, shown);
    }

    pub(in crate::app) fn key_failed(&mut self, message: CoreMessage) {
        self.key_feed.state.finish_generating();
        self.push_notice(Severity::Error, message);
    }

    pub(in crate::app) fn key_installed(&mut self, connection: &str, added: bool) {
        let key = if added { "gui.keys.installed" } else { "gui.keys.already_there" };
        self.push_notice(Severity::Info, i18n::text_with(key, &[("name", connection)]));
    }

    pub(in crate::app) fn authorized_keys_arrived(
        &mut self, connection: &str, outcome: Result<Vec<AuthorizedEntry>, CoreMessage>,
    ) {
        self.key_feed.state.apply_server(connection, outcome);
    }

    pub(in crate::app) fn keys_forget_connection(&mut self, connection: &str) {
        self.key_feed.state.forget_server(connection);
    }

    pub(in crate::app) fn show_keys(&mut self) {
        self.show_view(Workspace::Keys);
        self.core.send(Command::ListKeys);
        if self.key_feed.state.server.is_none()
            && let Some(connection) = self.sessions.active().map(|session| session.name.clone())
            && self.command_connections().contains(&connection)
        {
            self.key_server_chosen(connection);
        }
    }

    pub(in crate::app) fn key_generate_requested(&mut self) {
        if self.key_feed.state.generating {
            return;
        }
        self.show_keys();
        let draft = KeyDraft::new(&self.key_feed.state.keys);
        self.modals.push(Modal::KeyGenerate { draft: Box::new(draft), problem: None });
    }

    pub(in crate::app) fn key_draft_changed(&mut self, change: DraftChange) {
        if let Some(Modal::KeyGenerate { draft, problem }) = self.modals.front_mut() {
            *problem = None;
            draft.apply(change);
        }
    }

    pub(in crate::app) fn key_generate_rejected(&mut self) -> bool {
        let Some(Modal::KeyGenerate { draft, problem }) = self.modals.front_mut() else {
            return false;
        };
        *problem = draft.problem();
        problem.is_some()
    }

    pub(in crate::app) fn start_key_generation(&mut self, draft: &KeyDraft) {
        self.key_feed.state.generating = true;
        self.core.send(Command::GenerateKey {
            kind: draft.kind,
            name: draft.name.clone(),
            comment: draft.comment.trim().to_string(),
            passphrase: Passphrase::new(draft.passphrase.as_str().to_string()),
        });
    }

    pub(in crate::app) fn key_import_requested(&mut self) -> Task<Message> {
        Task::perform(pick_key_file(), Message::KeyImportPicked)
    }

    pub(in crate::app) fn key_import_picked(&mut self, path: Option<std::path::PathBuf>) {
        let Some(path) = path else {
            return;
        };
        self.show_keys();
        let draft = ImportDraft::new(path, &self.key_feed.state.keys);
        self.modals.push(Modal::KeyImport { draft: Box::new(draft), problem: None });
    }

    pub(in crate::app) fn key_import_draft_changed(&mut self, change: ImportChange) {
        if let Some(Modal::KeyImport { draft, problem }) = self.modals.front_mut() {
            *problem = None;
            draft.apply(change);
        }
    }

    pub(in crate::app) fn key_import_rejected(&mut self) -> bool {
        let Some(Modal::KeyImport { draft, problem }) = self.modals.front_mut() else {
            return false;
        };
        *problem = draft.problem();
        problem.is_some()
    }

    pub(in crate::app) fn start_key_import(&mut self, draft: &ImportDraft) {
        self.core.send(Command::ImportKey {
            path: draft.path.clone(),
            name: draft.name.clone(),
            passphrase: Passphrase::new(draft.passphrase.as_str().to_string()),
        });
    }

    pub(in crate::app) fn key_imported(&mut self, name: &str, fingerprint: &str) {
        let shown = i18n::text_with("gui.keys.imported", &[("name", name), ("fingerprint", fingerprint)]);
        self.push_notice(Severity::Info, shown);
    }

    pub(in crate::app) fn key_use_requested(&mut self, name: &str) {
        let Some(key) = self.key_feed.state.find(name).cloned() else {
            return;
        };
        let targets: Vec<String> = self
            .manager
            .entries()
            .iter()
            .filter(|entry| entry.source == porthmos_core::profiles::ConnectionSource::Profile)
            .filter(|entry| porthmos_core::snippet_protocol_runs_commands(&entry.protocol))
            .map(|entry| entry.name.clone())
            .collect();
        if targets.is_empty() {
            return self.push_notice(Severity::Warning, i18n::text("gui.keys.no_saved_connection"));
        }
        self.modals.push(Modal::KeyUse(Box::new(InstallDialog::new(key, targets, None))));
    }

    pub(in crate::app) fn key_use_target_chosen(&mut self, name: String) {
        if let Some(Modal::KeyUse(dialog)) = self.modals.front_mut()
            && dialog.targets.contains(&name)
        {
            dialog.chosen = Some(name);
        }
    }

    pub(in crate::app) fn key_use_rejected(&mut self) -> bool {
        matches!(self.modals.front(), Some(Modal::KeyUse(dialog)) if !dialog.can_install())
    }

    pub(in crate::app) fn start_key_use(&mut self, dialog: &InstallDialog) {
        let Some(connection) = dialog.chosen.clone() else {
            return;
        };
        let path = dialog.key.private_path.to_string_lossy().into_owned();
        self.core.send(Command::SetConnectionIdentity { connection, path: Some(path) });
    }

    pub(in crate::app) fn key_identity_cleared(&mut self) {
        let Some(Modal::KeyUse(dialog)) = self.modals.front() else {
            return;
        };
        let Some(connection) = dialog.chosen.clone() else {
            return;
        };
        self.modals.pop();
        self.core.send(Command::SetConnectionIdentity { connection, path: None });
    }

    pub(in crate::app) fn key_copy_public(&mut self, name: &str) -> Task<Message> {
        let Some(key) = self.key_feed.state.find(name) else {
            return Task::none();
        };
        let line = key.public_line.clone();
        self.push_notice(Severity::Info, i18n::text_with("gui.keys.copied", &[("name", name)]));
        iced::clipboard::write(line)
    }

    pub fn command_connections(&self) -> Vec<String> {
        self.snippet_targets()
            .into_iter()
            .filter(|target| target.connected && target.runs_commands)
            .map(|target| target.name)
            .collect()
    }

    pub(in crate::app) fn key_install_requested(&mut self, name: &str) {
        let Some(key) = self.key_feed.state.find(name).cloned() else {
            return;
        };
        let targets = self.command_connections();
        if targets.is_empty() {
            return self.push_notice(Severity::Warning, i18n::text("gui.keys.connect_first"));
        }
        let preferred = self.key_feed.state.server.as_ref().map(|server| server.connection.clone());
        self.modals.push(Modal::KeyInstall(Box::new(InstallDialog::new(key, targets, preferred.as_deref()))));
    }

    pub(in crate::app) fn key_install_target_chosen(&mut self, name: String) {
        if let Some(Modal::KeyInstall(dialog)) = self.modals.front_mut()
            && dialog.targets.contains(&name)
        {
            dialog.chosen = Some(name);
        }
    }

    pub(in crate::app) fn key_install_rejected(&mut self) -> bool {
        matches!(self.modals.front(), Some(Modal::KeyInstall(dialog)) if !dialog.can_install())
    }

    pub(in crate::app) fn start_key_install(&mut self, dialog: &InstallDialog) {
        let Some(connection) = dialog.chosen.clone() else {
            return;
        };
        self.key_feed.state.show_server(&connection);
        self.core.send(Command::InstallKey { connection, public_line: dialog.key.public_line.clone() });
    }

    pub(in crate::app) fn key_server_chosen(&mut self, connection: String) {
        self.key_feed.state.show_server(&connection);
        self.core.send(Command::ListAuthorizedKeys { connection });
    }

    pub(in crate::app) fn key_server_refresh_requested(&mut self) {
        if let Some(server) = &self.key_feed.state.server {
            let connection = server.connection.clone();
            self.key_server_chosen(connection);
        }
    }

    pub(in crate::app) fn key_remove_requested(&mut self, fingerprint: String) {
        let Some(server) = &self.key_feed.state.server else {
            return;
        };
        let label = match &server.list {
            crate::keys_view::ServerList::Loaded(rows) => rows
                .iter()
                .find(|row| row.fingerprint == fingerprint)
                .map(|row| if row.comment.is_empty() { row.fingerprint.clone() } else { row.comment.clone() }),
            _ => None,
        };
        let Some(label) = label else {
            return;
        };
        self.modals.push(Modal::ConfirmRemoveKey { connection: server.connection.clone(), fingerprint, label });
    }
}

#[cfg(test)]
mod tests;

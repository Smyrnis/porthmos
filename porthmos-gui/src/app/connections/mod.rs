use iced::keyboard;
use iced::widget::{Id, operation};
use iced::{Task, window};
use porthmos_core::i18n::label as tr;
use porthmos_core::profiles::ConnectionSource;
use porthmos_core::{Command, ConnectionState, SessionId, Severity};

use super::{App, Message};
use crate::connections::trial::TestState;
use crate::connections::{Manager, ManagerButtons, Screen};
use crate::drawer::TerminalSource;
use crate::modal::Modal;
use crate::shortcuts::KeyPress;
use crate::view::tunnel_list::stoppable;
use crate::windows::WindowKind;
use crate::workspace::Workspace;

impl App {
    pub fn manager_open(&self) -> bool {
        self.workspace == Workspace::Connections
    }

    pub(in crate::app) fn connections_has_keys(&self) -> bool {
        self.manager_open() || self.connection_dialog_open()
    }

    fn connection_dialog_open(&self) -> bool {
        matches!(self.connections_screen, Some(Screen::ConfirmDelete { .. } | Screen::MissingHost { .. }))
    }

    pub(in crate::app) fn show_page(&mut self, screen: Screen) {
        self.set_screen(Some(screen));
        self.set_workspace(Workspace::Connections);
    }

    pub(in crate::app) fn keeps_unfinished_page(&mut self) -> bool {
        let unfinished = match &self.connections_screen {
            Some(Screen::Form(state)) => state.changed() || matches!(state.test, Some(TestState::Running)),
            Some(Screen::Labels(_) | Screen::ImportSource(_) | Screen::ImportReview(_)) => true,
            _ => false,
        };
        if unfinished {
            self.set_workspace(Workspace::Connections);
            self.push_notice(Severity::Info, tr("Save or cancel the open page first"));
        }
        unfinished
    }

    pub(in crate::app) fn focus_new_window(&mut self, id: window::Id) -> Task<Message> {
        match self.windows.kind_of(id) {
            Some(WindowKind::Search) => operation::focus(App::search_input_id()),
            _ => Task::none(),
        }
    }

    pub(in crate::app) fn request_disconnect(&mut self, session: SessionId) {
        let Some(name) = self.sessions.by_id(session).map(|open| open.name.clone()) else {
            return;
        };
        let tunnels = self.tunnels().rows.iter();
        let tunnels = tunnels.filter(|row| row.spec.connection == name && stoppable(&row.status)).count();
        let remote = TerminalSource::Remote(session);
        let open = self.drawer().panes.iter().filter(|pane| pane.source == remote && pane.exited.is_none()).count();
        let terminals = open + self.drawer().wanted.iter().filter(|wanted| wanted.source == remote).count();
        let rows = self.transfers.rows().iter();
        let transfers = rows.filter(|row| row.session_id == Some(session) && !row.is_finished()).count();
        if tunnels + terminals + transfers == 0 {
            return self.core.send(Command::Disconnect { session });
        }
        self.modals.push(Modal::ConfirmDisconnect { session, name, tunnels, terminals, transfers });
    }

    pub fn manager(&self) -> &Manager {
        &self.manager
    }

    pub fn filter_input_id() -> Id {
        Id::new("manager-filter")
    }

    pub fn manager_buttons(&self) -> ManagerButtons {
        let buttons = self.manager.buttons();
        let busy =
            self.manager.selected_entry().is_some_and(|entry| self.connecting.as_deref() == Some(entry.name.as_str()));
        ManagerButtons { connect: buttons.connect && !busy, ..buttons }
    }

    pub fn connect_label(&self) -> String {
        let open = self
            .manager
            .selected_entry()
            .and_then(|entry| self.sessions.by_name(&entry.name))
            .is_some_and(|session| session.healthy);
        if open { tr("Switch to") } else { tr("Connect") }
    }

    pub fn link_state(&self, name: &str) -> ConnectionState {
        self.connection_states.get(name).copied().unwrap_or(ConnectionState::Disconnected)
    }

    pub fn protocol_name(&self, id: &str) -> String {
        self.core
            .protocols()
            .iter()
            .find(|info| info.id == id)
            .map_or_else(|| id.to_string(), |info| info.display_name.to_string())
    }

    pub(super) fn connect_profile(&mut self, name: &str) -> bool {
        let known = self.manager.entries().iter().any(|entry| {
            entry.name == name && matches!(entry.source, ConnectionSource::Profile | ConnectionSource::SshConfig)
        });
        if !known {
            self.push_notice(Severity::Warning, tr("That connection no longer exists"));
            return false;
        }
        if let Some(session) = self.sessions.by_name(name) {
            let (id, healthy) = (session.id, session.healthy);
            if healthy {
                self.sessions.activate(id);
                return true;
            }
            self.core.send(Command::Disconnect { session: id });
        }
        self.core.send(Command::Connect { profile: name.to_string() });
        true
    }

    pub(in crate::app) fn set_screen(&mut self, screen: Option<Screen>) {
        if let Some(Screen::ImportReview(view)) = &self.connections_screen
            && !matches!(screen, Some(Screen::ImportReview(_)))
        {
            self.core.send(Command::CancelImport { import_id: view.import_id() });
        }
        if !matches!(screen, Some(Screen::Form(_))) {
            self.cancel_running_test();
        }
        let closing = screen.is_none();
        self.connections_screen = screen;
        if closing {
            self.manager.set_filter(String::new());
            if self.manager_open() {
                self.set_workspace(Workspace::Files);
            }
        }
    }

    fn back_to_files(&mut self) {
        if matches!(self.connections_screen, Some(Screen::List)) {
            self.set_screen(None);
        }
        self.set_workspace(Workspace::Files);
    }

    fn connect_selected(&mut self) {
        if !self.manager_buttons().connect {
            return;
        }
        let Some(name) = self.manager.selected_entry().map(|entry| entry.name.clone()) else {
            return;
        };
        let switching = self.sessions.by_name(&name).is_some_and(|session| session.healthy);
        if !self.connect_profile(&name) {
            return;
        }
        if switching {
            self.back_to_files();
        } else {
            self.manager_connecting = Some(name);
        }
    }

    pub(in crate::app) fn manager_connection_finished(&mut self, name: &str, connected: bool) {
        if self.manager_connecting.as_deref() != Some(name) {
            return;
        }
        self.manager_connecting = None;
        if connected && matches!(self.connections_screen, Some(Screen::List)) {
            self.set_screen(None);
        }
    }

    pub(in crate::app) fn manager_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ManagerToggled => {
                if self.manager_open() {
                    return Task::none();
                }
                if self.connections_screen.is_none() {
                    self.set_screen(Some(Screen::List));
                }
                self.set_workspace(Workspace::Connections);
                self.core.send(Command::ListProfiles);
                if matches!(self.connections_screen, Some(Screen::List)) {
                    return operation::focus(App::filter_input_id());
                }
            }
            Message::ManagerFilterTyped(text) => self.manager.set_filter(text),
            Message::ManagerRowPressed(row) => self.manager.select_row(row),
            Message::ManagerRowActivated(row) => {
                self.manager.select_row(row);
                self.connect_selected();
            }
            Message::ManagerGroupToggled(path) => {
                self.manager.toggle_group(&path);
                self.remember_open_groups();
            }
            Message::ManagerConnect => self.connect_selected(),
            _ => {}
        }
        Task::none()
    }

    pub(in crate::app) fn connections_key(&mut self, press: &KeyPress) -> Task<Message> {
        use keyboard::Key;
        use keyboard::key::Named;
        let captured = self.form_prompt_open() || self.connection_dialog_open();
        match &press.key {
            Key::Named(Named::Escape | Named::Enter | Named::ArrowUp | Named::ArrowDown) => self.manager_key(press),
            _ if captured => {}
            _ => return self.global_shortcut(press),
        }
        Task::none()
    }

    fn manager_key(&mut self, press: &KeyPress) {
        use keyboard::Key;
        use keyboard::key::Named;
        if self.form_prompt_open() {
            if press.key == Key::Named(Named::Escape) {
                self.cancel_prompt();
            }
            return;
        }
        let on_list = matches!(self.connections_screen, Some(Screen::List));
        match &press.key {
            Key::Named(Named::Escape) if on_list => self.set_screen(None),
            Key::Named(Named::Escape) => {
                let discards = match self.connections_screen.as_mut() {
                    Some(Screen::Form(state)) => state.escape_discards(),
                    _ => true,
                };
                if discards {
                    self.set_screen(Some(Screen::List));
                }
            }
            Key::Named(Named::Enter) => match self.connections_screen {
                Some(Screen::List) => self.connect_selected(),
                Some(Screen::ConfirmDelete { .. }) => self.set_screen(Some(Screen::List)),
                _ => {}
            },
            Key::Named(Named::ArrowDown) if on_list => self.manager.move_selection(true),
            Key::Named(Named::ArrowUp) if on_list => self.manager.move_selection(false),
            _ => {}
        }
    }
}

mod editing;
mod prompts;
mod trial;

#[cfg(test)]
mod tests;

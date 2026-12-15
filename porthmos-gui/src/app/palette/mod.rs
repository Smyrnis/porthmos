use iced::Task;
use iced::keyboard::key::Named;
use iced::widget::{Id, operation};
use porthmos_core::edit::printable;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::listing::Row;
use porthmos_core::profiles::ConnectionSource;
use porthmos_core::{Command, Location};

use super::{App, Message, PanelSide};
use crate::geometry::ROW_HEIGHT;
use crate::palette::{Entry, Group, PaletteState, Target};
use crate::settings_view::SettingsCategory;
use crate::shortcuts::{self, Action, KeyPress};
use crate::tools::Tool;
use crate::view::tools::list_height;
use crate::workspace::Workspace;

type Available = fn(&App) -> bool;

const COMMANDS: &[(Action, Available)] = &[
    (Action::Copy, |app| app.transfer_possible(app.active)),
    (Action::Move, |app| app.transfer_possible(app.active)),
    (Action::Preview, App::single_file),
    (Action::Edit, App::single_file),
    (Action::NewFolder, |app| app.panel_of(app.active).is_some()),
    (Action::Rename, |app| app.panel_of(app.active).is_some_and(|panel| panel.cursor_entry().is_some())),
    (Action::Permissions, |app| app.panel_of(app.active).is_some_and(|panel| !panel.target_entries().is_empty())),
    (Action::Properties, |app| app.panel_of(app.active).is_some_and(|panel| !panel.target_entries().is_empty())),
    (Action::Delete, |app| app.panel_of(app.active).is_some_and(|panel| !panel.target_entries().is_empty())),
    (Action::Refresh, |app| app.location_of(app.active).is_some()),
    (Action::SelectAll, |_| true),
    (Action::ToggleHidden, |_| true),
    (Action::CycleSort, |_| true),
    (Action::StartFilter, |_| true),
    (Action::SwitchPanel, |_| true),
    (Action::TwoPanes, |_| true),
    (Action::NextTab, |_| true),
    (Action::PreviousTab, |_| true),
    (Action::ToggleQueue, |_| true),
    (Action::ShowFiles, |_| true),
    (Action::ShowConnections, |_| true),
    (Action::ToggleAgent, |_| true),
    (Action::Search, |_| true),
    (Action::Bookmarks, |_| true),
    (Action::BookmarkHere, |_| true),
    (Action::History, |_| true),
    (Action::Sync, App::sync_possible),
    (Action::CompareFolders, App::compare_possible),
    (Action::Terminal, App::terminal_possible),
    (Action::TerminalExternal, App::terminal_possible),
    (Action::TerminalToggle, |_| true),
    (Action::TerminalFocus, |app| app.drawer.active_pane().is_some()),
    (Action::TerminalCopy, |app| app.drawer.active_pane().is_some()),
    (Action::AskAgentAboutSelection, |app| app.terminal_copy_text().is_some() && app.agent_name().is_some()),
    (Action::TerminalPaste, |app| app.drawer.active_pane().is_some_and(|pane| pane.exited.is_none())),
    (Action::TerminalSearch, |app| app.drawer.active_pane().is_some()),
    (Action::TerminalNewTab, App::terminal_new_tab_possible),
    (Action::TerminalCloseTab, |app| app.drawer.active_tab().is_some()),
    (Action::TerminalNextTab, |app| app.drawer.tabs.len() > 1),
    (Action::TerminalPreviousTab, |app| app.drawer.tabs.len() > 1),
    (Action::TerminalClosePane, |app| app.drawer.active_pane().is_some()),
    (Action::TerminalSplitRight, App::terminal_split_possible),
    (Action::TerminalSplitDown, App::terminal_split_possible),
    (Action::TerminalFocusLeft, App::terminal_has_panes_to_focus),
    (Action::TerminalFocusRight, App::terminal_has_panes_to_focus),
    (Action::TerminalFocusUp, App::terminal_has_panes_to_focus),
    (Action::TerminalFocusDown, App::terminal_has_panes_to_focus),
    (Action::TerminalOpenDirectory, App::terminal_directory_openable),
    (Action::TerminalChangeDirectory, App::terminal_directory_changeable),
    (Action::ShowTunnels, |_| true),
    (Action::NewTunnel, |_| true),
    (Action::ShowSnippets, |_| true),
    (Action::NewSnippet, |_| true),
    (Action::ImportSnippets, |_| true),
    (Action::ExportSnippets, |app| !app.snippets().rows.is_empty()),
    (Action::ShowAudit, |_| true),
    (Action::ShowActivity, |_| true),
    (Action::ShowKeys, |_| true),
    (Action::GenerateKey, |_| true),
    (Action::ImportKey, |_| true),
    (Action::ShowHealth, |_| true),
    (Action::ShowServices, |_| true),
    (Action::ShowPorts, |_| true),
    (Action::ShowLogs, |_| true),
    (Action::ShowContainers, |_| true),
    (Action::Settings, |_| true),
    (Action::CheckForUpdates, |_| true),
    (Action::CopyAgentConversation, |app| app.agent_conversation_text().is_some()),
    (Action::AskAgentAboutLog, |app| app.agent_log_question().is_some()),
    (Action::AskAgentAboutService, |app| app.agent_service_question().is_some()),
    (Action::AskAgentAboutProcess, |app| app.agent_process_question().is_some()),
    (Action::AskAgentAboutFile, |app| app.agent_file_question().is_some()),
    (Action::RestartService, |app| app.services_key_ready(Action::RestartService)),
    (Action::ShowServiceLogs, |app| app.services_key_ready(Action::ShowServiceLogs)),
    (Action::Quit, |_| true),
];

fn manager_title() -> String {
    tr("Connection manager")
}

impl App {
    pub fn palette_input_id() -> Id {
        Id::new("palette-input")
    }

    pub(in crate::app) fn open_palette(&mut self) {
        if self.modals.front().is_some() {
            return;
        }
        let entries = self.palette_entries();
        self.open_tool(Tool::Palette(PaletteState::new(entries)));
        self.core.send(Command::ListProfiles);
    }

    pub(in crate::app) fn palette_profiles_changed(&mut self) {
        if !matches!(self.tool, Some(Tool::Palette(_))) {
            return;
        }
        let entries = self.palette_entries();
        if let Some(Tool::Palette(state)) = self.tool.as_mut() {
            state.replace_entries(entries);
        }
    }

    pub(in crate::app) fn palette_entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        for (action, available) in COMMANDS {
            if available(self) && (self.workspace.shows_files() || !action.needs_files()) {
                entries.push(Entry {
                    group: Group::Commands,
                    label: action.title().to_string(),
                    hint: self.shortcuts.label_for(*action).map(|hint| printable(&hint)),
                    target: Target::Command(*action),
                });
            }
        }
        for (feature, registered) in crate::features::Features::actions() {
            let action = Action::Feature(feature, registered.name);
            if self.features.action_available(feature, registered.name) && !action.needs_files() {
                entries.push(Entry {
                    group: Group::Commands,
                    label: action.title(),
                    hint: self.shortcuts.label_for(action).map(|hint| printable(&hint)),
                    target: Target::Command(action),
                });
            }
        }
        if !self.reopen_offer.is_empty() {
            entries.push(Entry {
                group: Group::Commands,
                label: i18n::text("palette.reopen"),
                hint: None,
                target: Target::Reopen,
            });
        }
        entries.push(Entry {
            group: Group::Commands,
            label: manager_title(),
            hint: None,
            target: Target::ConnectionManager,
        });
        for category in SettingsCategory::ALL {
            entries.push(Entry {
                group: Group::Commands,
                label: i18n::text_with("palette.settings_category", &[("name", &category.title())]),
                hint: None,
                target: Target::Settings(category),
            });
        }
        for profile in self.manager.entries() {
            let open = self.sessions.by_name(&profile.name).is_some_and(|session| session.healthy);
            if !open && matches!(profile.source, ConnectionSource::Profile | ConnectionSource::SshConfig) {
                entries.push(Entry {
                    group: Group::Hosts,
                    label: printable(&i18n::text_with("gui.palette.connect", &[("name", &profile.name)])),
                    hint: Some(printable(&self.protocol_name(&profile.protocol))),
                    target: Target::Connect(profile.name.clone()),
                });
            }
        }
        for tab in self.sessions.names() {
            entries.push(Entry {
                group: Group::Hosts,
                label: printable(&i18n::text_with("gui.palette.disconnect", &[("name", &tab.name)])),
                hint: Some(tr("connected")),
                target: Target::Disconnect(tab.id),
            });
        }
        self.push_file_entries(&mut entries);
        entries
    }

    fn push_file_entries(&self, entries: &mut Vec<Entry>) {
        for side in [PanelSide::Local, PanelSide::Remote] {
            let (Some(location), Some(panel)) = (self.location_of(side), self.panel_of(side)) else {
                continue;
            };
            let hint = match side {
                PanelSide::Local => tr("local"),
                PanelSide::Remote => self.sessions.active().map(|session| printable(&session.name)).unwrap_or_default(),
            };
            for row in panel.rows() {
                let Row::Entry(entry) = row else {
                    continue;
                };
                let suffix = if entry.is_dir { "/" } else { "" };
                entries.push(Entry {
                    group: Group::Files,
                    label: printable(&format!("{}{suffix}", entry.name)),
                    hint: Some(hint.clone()),
                    target: Target::File { location, name: entry.name.clone() },
                });
            }
        }
    }

    pub(in crate::app) fn run_palette_target(&mut self, target: Target) -> Task<Message> {
        self.close_tool();
        match target {
            Target::Command(action) => return self.perform(action),
            Target::ConnectionManager => return self.manager_message(Message::ManagerToggled),
            Target::Settings(category) => {
                let opening = self.open_settings();
                let shown = self.settings_message(Message::SettingsCategoryChosen(category));
                return Task::batch([opening, shown]);
            }
            Target::Connect(name) => {
                self.connect_profile(&name);
            }
            Target::Disconnect(session) => self.request_disconnect(session),
            Target::Reopen => self.reopen_pressed(),
            Target::File { location, name } => return self.show_file(location, &name),
        }
        Task::none()
    }

    fn show_file(&mut self, location: Location, name: &str) -> Task<Message> {
        if !self.show_location(location) {
            return Task::none();
        }
        self.show_view(Workspace::Files);
        let side = self.active;
        let Some(pane) = self.side_mut(side) else {
            return Task::none();
        };
        let row = pane.panel.rows().iter().position(|row| matches!(row, Row::Entry(entry) if entry.name == name));
        let Some(row) = row else {
            return Task::none();
        };
        pane.panel.set_cursor(row);
        self.reveal_cursor(side)
    }

    fn activate_palette(&mut self) -> Task<Message> {
        let Some(Tool::Palette(state)) = &self.tool else {
            return Task::none();
        };
        let Some(target) = state.selected_entry().map(|entry| entry.target.clone()) else {
            return Task::none();
        };
        self.run_palette_target(target)
    }

    fn palette_page(&self) -> isize {
        let Some(tool) = self.tool.as_ref() else {
            return 1;
        };
        ((list_height(tool, self.window_size) / ROW_HEIGHT) as isize - 1).max(1)
    }

    pub(in crate::app) fn palette_key(&mut self, press: &KeyPress) -> Task<Message> {
        let (key, modifiers) = shortcuts::effective(press);
        if self.shortcuts.action_for(&key, modifiers) == Some(Action::Palette) {
            self.close_tool();
            return Task::none();
        }
        let page = self.palette_page();
        let delta = match &press.key {
            iced::keyboard::Key::Named(Named::Escape) => {
                self.close_tool();
                return Task::none();
            }
            iced::keyboard::Key::Named(Named::Enter) => return self.activate_palette(),
            iced::keyboard::Key::Named(Named::ArrowDown) => 1,
            iced::keyboard::Key::Named(Named::ArrowUp) => -1,
            iced::keyboard::Key::Named(Named::PageDown) => page,
            iced::keyboard::Key::Named(Named::PageUp) => -page,
            _ => return Task::none(),
        };
        if let Some(Tool::Palette(state)) = self.tool.as_mut() {
            state.move_selection(delta);
        }
        self.reveal_selection()
    }

    pub(in crate::app) fn palette_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PaletteTyped(text) => {
                if let Some(Tool::Palette(state)) = self.tool.as_mut() {
                    state.set_query(text);
                }
                self.tool_scroll = 0.0;
                return operation::scroll_to(App::tool_list_id(), operation::AbsoluteOffset { x: None, y: Some(0.0) });
            }
            Message::PaletteRowPressed(row) => {
                if let Some(Tool::Palette(state)) = self.tool.as_mut() {
                    state.select(row);
                }
            }
            Message::PaletteRowActivated(row) => {
                if let Some(Tool::Palette(state)) = self.tool.as_mut() {
                    state.select(row);
                }
                return self.activate_palette();
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;

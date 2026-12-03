use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{Id, operation};
use iced::{Size, Task};
use porthmos_core::delete_prompt::this_computer;
use porthmos_core::preview::PreviewSlot;
use porthmos_core::{Command, Entry, Location};

use super::{App, Message};
use crate::geometry::{ROW_HEIGHT, scroll_to_show};
use crate::search::{PreviewSync, SearchState, result_parent};
use crate::shortcuts::KeyPress;
use crate::view::search::search_list_height;
use crate::workspace::Workspace;

impl App {
    pub fn search_state(&self) -> Option<&SearchState> {
        self.search.as_ref()
    }

    #[cfg(test)]
    pub fn search_scroll(&self) -> f32 {
        self.search_scroll
    }

    pub fn search_preview_scroll(&self) -> f32 {
        self.search_preview_scroll
    }

    pub fn search_preview_id() -> Id {
        Id::new("search-preview")
    }

    pub fn search_input_id() -> Id {
        Id::new("search-pattern")
    }

    pub fn search_list_id() -> Id {
        Id::new("search-list")
    }

    pub fn search_page_size(&self) -> Size {
        self.frame().workspace.size()
    }

    #[cfg(test)]
    pub fn keeps_search(&self) -> Option<&SearchState> {
        self.kept_search.as_ref().map(|(state, _)| state)
    }

    pub fn search_place(&self) -> String {
        match self.search.as_ref().map(SearchState::location) {
            Some(Location::Session(id)) => {
                self.sessions.by_id(id).map_or_else(|| id.to_string(), |session| session.name.clone())
            }
            _ => this_computer(),
        }
    }

    fn new_search(&self) -> Option<SearchState> {
        let side = self.active;
        let location = self.location_of(side)?;
        let root = self.panel_of(side).map(|panel| panel.path().clone())?;
        Some(SearchState::new(location, root).with_preview(self.gui_settings.search_preview))
    }

    pub(in crate::app) fn open_search(&mut self) -> Task<Message> {
        let mut reveal = Task::none();
        if self.workspace != Workspace::Search {
            let Some(fresh) = self.new_search() else {
                return Task::none();
            };
            let kept = self
                .kept_search
                .take()
                .filter(|(state, folder)| state.location() == fresh.location() && fresh.root() == folder);
            self.set_workspace(Workspace::Search);
            match kept {
                Some((mut state, _)) => {
                    state.set_preview_enabled(self.gui_settings.search_preview);
                    self.search = Some(state);
                    self.sync_search_preview();
                    reveal = self.reveal_search_selection();
                }
                None => self.search = Some(fresh),
            }
        }
        Task::batch([operation::focus(App::search_input_id()), reveal])
    }

    pub(in crate::app) fn cancel_search_work(&mut self) {
        let Some(state) = &self.search else {
            return;
        };
        let had_preview = state.preview().is_some();
        self.next_search_request();
        self.core.send(Command::CancelSearch);
        if had_preview {
            self.cancel_search_preview();
        }
    }

    fn cancel_search_preview(&mut self) {
        self.core.send(Command::CancelPreview { slot: PreviewSlot::Pane });
    }

    pub(in crate::app) fn apply_search_preview_setting(&mut self, enabled: bool) {
        let Some(state) = self.search.as_mut() else {
            return;
        };
        let had_preview = state.preview().is_some();
        state.set_preview_enabled(enabled);
        if had_preview {
            self.cancel_search_preview();
        }
        self.sync_search_preview();
    }

    pub(in crate::app) fn drop_search(&mut self) {
        self.cancel_search_work();
        self.search = None;
        self.search_scroll = 0.0;
        self.search_preview_scroll = 0.0;
    }

    pub(in crate::app) fn close_search(&mut self) {
        if self.workspace == Workspace::Search {
            self.set_workspace(Workspace::Files);
        }
    }

    pub(in crate::app) fn close_search_on(&mut self, location: Location) {
        if self.kept_search.as_ref().is_some_and(|(state, _)| state.location() == location) {
            self.kept_search = None;
        }
        if self.search.as_ref().is_some_and(|state| state.location() == location) {
            self.close_search();
        }
    }

    fn current_search(&mut self, request_id: u64) -> Option<&mut SearchState> {
        self.search.as_mut().filter(|state| state.request_id() == request_id)
    }

    fn next_search_request(&mut self) -> u64 {
        let request_id = self.next_search_id;
        self.next_search_id += 1;
        if let Some(state) = self.search.as_mut() {
            state.expect_request(request_id);
        }
        request_id
    }

    pub(in crate::app) fn search_found(&mut self, request_id: u64, entry: Entry) {
        let Some(state) = self.current_search(request_id) else {
            return;
        };
        state.found(entry);
        self.sync_search_preview();
    }

    pub(in crate::app) fn search_done(&mut self, request_id: u64, truncated: bool, unreadable: usize) {
        if let Some(state) = self.current_search(request_id) {
            state.finished(truncated, unreadable);
        }
    }

    pub(in crate::app) fn search_failed(&mut self, request_id: u64, message: porthmos_core::Message) {
        if let Some(state) = self.current_search(request_id) {
            state.failed(message);
        }
    }

    fn sync_search_preview(&mut self) {
        let request_id = self.next_preview_id;
        let Some(state) = self.search.as_mut() else {
            return;
        };
        let location = state.location();
        match state.sync_preview(request_id) {
            PreviewSync::Keep => {}
            PreviewSync::Cancel => {
                self.search_preview_scroll = 0.0;
                self.cancel_search_preview();
            }
            PreviewSync::Request { path } => {
                self.search_preview_scroll = 0.0;
                self.next_preview_id += 1;
                self.core.send(Command::PreviewHint { request_id, location, path });
            }
        }
    }

    fn open_search_result(&mut self) {
        let Some(state) = &self.search else {
            return;
        };
        let Some(entry) = state.selected().cloned() else {
            return;
        };
        let location = state.location();
        let parent = result_parent(&entry);
        if self.show_location(location) {
            self.cancel_search_work();
            if let Some(mut state) = self.search.take() {
                state.finished(true, 0);
                self.kept_search = Some((state, parent.clone()));
            }
            self.set_workspace(Workspace::Files);
            self.reveal(location, parent, entry.path);
        }
    }

    fn move_search_selection(&mut self, down: bool) {
        if let Some(state) = self.search.as_mut() {
            state.move_selection(down);
        }
        self.sync_search_preview();
    }

    fn reveal_search_selection(&mut self) -> Task<Message> {
        let Some(state) = &self.search else {
            return Task::none();
        };
        let Some(row) = state.selected_row() else {
            return Task::none();
        };
        let viewport = search_list_height(self.search_page_size(), state.preview_enabled());
        let target = scroll_to_show(row, self.search_scroll, viewport, ROW_HEIGHT);
        if target == self.search_scroll {
            return Task::none();
        }
        self.search_scroll = target;
        operation::scroll_to(App::search_list_id(), operation::AbsoluteOffset { x: None, y: Some(target) })
    }

    pub(in crate::app) fn search_page_key(&mut self, press: &KeyPress) -> Task<Message> {
        let held = press.modifiers.control() || press.modifiers.alt() || press.modifiers.logo();
        match &press.key {
            Key::Named(Named::Escape) => self.close_search(),
            Key::Named(Named::Enter) => self.open_search_result(),
            Key::Named(direction @ (Named::ArrowDown | Named::ArrowUp)) => {
                self.move_search_selection(*direction == Named::ArrowDown);
                return self.reveal_search_selection();
            }
            Key::Character(_) | Key::Named(Named::Space) if !held => return self.refocused_typing(press),
            _ => return self.global_shortcut(press),
        }
        Task::none()
    }

    fn refocused_typing(&mut self, press: &KeyPress) -> Task<Message> {
        let Some(text) = press.text.as_deref().filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        else {
            return Task::none();
        };
        let Some(state) = &self.search else {
            return Task::none();
        };
        let typed = format!("{}{}", state.pattern(), text);
        Task::batch([self.search_message(Message::SearchTyped(typed)), operation::focus(App::search_input_id())])
    }

    pub(in crate::app) fn search_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SearchClosed => self.close_search(),
            Message::SearchTyped(text) => {
                let Some(state) = self.search.as_mut() else {
                    return Task::none();
                };
                let had_preview = state.preview().is_some();
                let request = state.set_pattern(text);
                let request_id = self.next_search_request();
                let command = match request {
                    Some(request) => Command::Search {
                        request_id,
                        location: request.location,
                        root: request.root,
                        pattern: request.pattern,
                    },
                    None => Command::CancelSearch,
                };
                self.core.send(command);
                if had_preview {
                    self.cancel_search_preview();
                }
                self.search_preview_scroll = 0.0;
                self.search_scroll = 0.0;
                return operation::scroll_to(
                    App::search_list_id(),
                    operation::AbsoluteOffset { x: None, y: Some(0.0) },
                );
            }
            Message::SearchRowPressed(row) => self.select_search_row(row),
            Message::SearchRowActivated(row) => {
                self.select_search_row(row);
                self.open_search_result();
            }
            Message::SearchOpenPressed => self.open_search_result(),
            Message::SearchPreviewScrolled(offset) => self.search_preview_scroll = offset,
            _ => {}
        }
        Task::none()
    }

    fn select_search_row(&mut self, row: usize) {
        if let Some(state) = self.search.as_mut() {
            state.select(row);
        }
        self.sync_search_preview();
    }
}

#[cfg(test)]
mod tests;

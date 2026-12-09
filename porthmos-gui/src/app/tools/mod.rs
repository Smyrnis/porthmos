use iced::Task;
use iced::keyboard;
use iced::widget::{Id, operation};
use porthmos_core::config::bookmarks::Bookmark;
use porthmos_core::history::HistoryEntry;
use porthmos_core::i18n;
use porthmos_core::preview::PreviewSlot;
use porthmos_core::{Command, Location, Severity};

use super::{App, Message, PanelSide};
use crate::bookmarks::{BookmarksState, Goto, default_label, goto};
use crate::drawer::DrawerView;
use crate::geometry::{ROW_HEIGHT, scroll_to_show};
use crate::history_view::{HistoryState, details};
use crate::modal::Modal;
use crate::shortcuts::{self, KeyPress};
use crate::tools::Tool;
use crate::view::history::{list_height as history_list_height, page_list_height};
use crate::view::tools::list_height;
use crate::workspace::Workspace;

fn scroll_history_to(offset: f32) -> Task<Message> {
    operation::scroll_to(App::history_list_id(), operation::AbsoluteOffset { x: None, y: Some(offset) })
}

impl App {
    pub fn tool(&self) -> Option<&Tool> {
        self.tool.as_ref()
    }

    pub fn tool_scroll(&self) -> f32 {
        self.tool_scroll
    }

    #[cfg(test)]
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    pub fn history(&self) -> Option<&HistoryState> {
        self.history.as_ref()
    }

    pub fn history_focused(&self) -> bool {
        self.history_focused
    }

    #[cfg(test)]
    pub fn history_scroll(&self) -> f32 {
        self.history_scroll
    }

    pub fn history_list_id() -> Id {
        Id::new("history-list")
    }

    pub fn history_filter_id() -> Id {
        Id::new("history-filter")
    }

    pub fn tool_list_id() -> Id {
        Id::new("tool-list")
    }

    pub(in crate::app) fn tool_input_id(&self) -> Option<Id> {
        self.tool.as_ref().and_then(|tool| match tool {
            Tool::Bookmarks(_) => None,
            Tool::Preview(_) => None,
            Tool::Palette(_) => Some(App::palette_input_id()),
            Tool::Sync => None,
        })
    }

    pub(in crate::app) fn open_tool(&mut self, tool: Tool) {
        self.close_tool();
        self.tool = Some(tool);
        self.tool_scroll = 0.0;
        self.tool_version += 1;
    }

    pub(in crate::app) fn open_bookmarks(&mut self) {
        let items = self.bookmarks.clone();
        self.open_tool(Tool::Bookmarks(BookmarksState::new(items)));
    }

    pub(in crate::app) fn show_history(&mut self) -> Task<Message> {
        if self.modals.front().is_some() {
            return Task::none();
        }
        self.close_tool();
        self.show_bottom(DrawerView::History);
        self.history.get_or_insert_with(|| HistoryState::new(Vec::new()));
        self.history_focused = true;
        self.history_scroll = 0.0;
        self.core.send(Command::ListHistory);
        Task::batch([operation::focus(App::history_filter_id()), scroll_history_to(0.0)])
    }

    pub(in crate::app) fn history_shown(&self) -> bool {
        self.workspace == Workspace::Transfers
            || (self.workspace.shows_bottom_panel() && self.bottom_view() == Some(DrawerView::History))
    }

    pub(in crate::app) fn history_has_keys(&self) -> bool {
        self.history_focused && self.history_shown() && self.filtering.is_none()
    }

    pub(in crate::app) fn history_key(&mut self, press: &KeyPress) -> Task<Message> {
        use keyboard::Key;
        use keyboard::key::Named;
        match &press.key {
            Key::Named(Named::Escape) => {
                self.history_focused = false;
                return operation::focus(Id::new("nothing"));
            }
            Key::Named(Named::Enter) => self.show_history_details(),
            Key::Named(direction @ (Named::ArrowDown | Named::ArrowUp)) => {
                if let Some(state) = self.history.as_mut() {
                    state.move_selection(*direction == Named::ArrowDown);
                }
                return self.reveal_history_selection();
            }
            _ => return self.global_shortcut(press),
        }
        Task::none()
    }

    pub(in crate::app) fn global_shortcut(&mut self, press: &KeyPress) -> Task<Message> {
        let held = press.modifiers.control() || press.modifiers.alt() || press.modifiers.logo();
        let typed = matches!(press.key, keyboard::Key::Character(_)) && !held;
        let (key, modifiers) = shortcuts::effective(press);
        match self.shortcuts.action_for(&key, modifiers) {
            Some(action) if !typed && !action.needs_files() => self.perform(action),
            _ => Task::none(),
        }
    }

    fn reveal_history_selection(&mut self) -> Task<Message> {
        let Some(row) = self.history.as_ref().and_then(HistoryState::selected_row) else {
            return Task::none();
        };
        let viewport = if self.workspace == Workspace::Transfers {
            page_list_height(self.frame().workspace.height)
        } else {
            history_list_height(self.window_size.height)
        };
        let target = scroll_to_show(row, self.history_scroll, viewport, ROW_HEIGHT);
        if target == self.history_scroll {
            return Task::none();
        }
        self.history_scroll = target;
        scroll_history_to(target)
    }

    fn select_history_row(&mut self, row: usize) {
        self.history_focused = true;
        if let Some(state) = self.history.as_mut() {
            state.select(row);
        }
    }

    pub(in crate::app) fn history_arrived(&mut self, entries: Vec<HistoryEntry>) {
        if let Some(state) = self.history.as_mut() {
            state.replace(entries);
        }
    }

    pub(in crate::app) fn open_bookmark_dialog(&mut self) {
        let side = self.active;
        let Some(location) = self.location_of(side) else {
            return;
        };
        let Some(path) = self.panel_of(side).map(|panel| panel.path().clone()) else {
            return;
        };
        let text = default_label(&path);
        self.modals.push(Modal::BookmarkName { location, path, text, error: None });
    }

    pub(in crate::app) fn close_tool(&mut self) {
        match self.tool.take() {
            Some(Tool::Preview(state)) => {
                if state.is_loading() {
                    self.core.send(Command::CancelPreview { slot: PreviewSlot::Tool });
                }
            }
            Some(Tool::Sync) => self.cancel_sync_review(),
            _ => {}
        }
    }

    pub(in crate::app) fn bookmarks_arrived(&mut self, items: Vec<Bookmark>) {
        if let Some(Tool::Bookmarks(state)) = self.tool.as_mut() {
            state.replace(items.clone());
        }
        self.bookmarks = items;
    }

    pub(in crate::app) fn show_location(&mut self, location: Location) -> bool {
        match location {
            Location::Local => self.active = PanelSide::Local,
            Location::Session(id) => {
                if !self.sessions.activate(id) {
                    return false;
                }
                self.active = PanelSide::Remote;
            }
        }
        true
    }

    fn go_to_bookmark(&mut self) {
        let Some(Tool::Bookmarks(state)) = &self.tool else {
            return;
        };
        let Some(bookmark) = state.selected().map(|(_, bookmark)| bookmark.clone()) else {
            return;
        };
        if self.visit(&bookmark) {
            self.close_tool();
        }
    }

    fn visit(&mut self, bookmark: &Bookmark) -> bool {
        let (location, path) = match goto(bookmark, &self.sessions) {
            Goto::Local(path) => (Location::Local, path),
            Goto::Session { id, path } => (Location::Session(id), path),
            Goto::NotConnected(host) => {
                self.push_notice(Severity::Warning, i18n::text_with("gui.bookmarks.connect_first", &[("host", &host)]));
                return false;
            }
        };
        self.set_workspace(Workspace::Files);
        if self.show_location(location) {
            self.navigate(location, path);
        }
        true
    }

    fn remove_bookmark(&mut self) {
        let Some(Tool::Bookmarks(state)) = &self.tool else {
            return;
        };
        if let Some((index, _)) = state.selected() {
            self.core.send(Command::RemoveBookmark { index });
        }
    }

    fn show_history_details(&mut self) {
        let Some(state) = &self.history else {
            return;
        };
        let Some(entry) = state.selected() else {
            return;
        };
        let (title, body) = details(entry, &chrono::Local);
        self.modals.push(Modal::Info { title, body });
    }

    fn ask_clear_history(&mut self) {
        if self.history.as_ref().is_some_and(|state| state.total() > 0) {
            self.modals.push(Modal::ConfirmClearHistory);
        }
    }

    fn selected_row(&self) -> Option<usize> {
        match self.tool.as_ref()? {
            Tool::Bookmarks(state) => state.selected().map(|(row, _)| row),
            Tool::Preview(_) => None,
            Tool::Palette(state) => (state.hit_count() > 0).then(|| state.selected_line()),
            Tool::Sync => (self.sync_view.matched() > 0).then(|| self.sync_view.cursor()),
        }
    }

    fn move_tool_selection(&mut self, down: bool) {
        match self.tool.as_mut() {
            Some(Tool::Bookmarks(state)) => state.move_selection(down),
            Some(Tool::Sync) => self.sync_view.move_cursor(if down { 1 } else { -1 }),
            Some(Tool::Preview(_) | Tool::Palette(_)) | None => {}
        }
    }

    fn activate_tool_selection(&mut self) {
        match self.tool {
            Some(Tool::Bookmarks(_)) => self.go_to_bookmark(),
            Some(Tool::Preview(_) | Tool::Palette(_) | Tool::Sync) | None => {}
        }
    }

    fn select_tool_row(&mut self, row: usize) {
        match self.tool.as_mut() {
            Some(Tool::Bookmarks(state)) => state.select(row),
            Some(Tool::Preview(_) | Tool::Palette(_) | Tool::Sync) | None => {}
        }
    }

    pub(in crate::app) fn reveal_selection(&mut self) -> Task<Message> {
        let Some(tool) = self.tool.as_ref() else {
            return Task::none();
        };
        let Some(row) = self.selected_row() else {
            return Task::none();
        };
        let viewport = list_height(tool, self.window_size);
        let target = scroll_to_show(row, self.tool_scroll, viewport, ROW_HEIGHT);
        if target == self.tool_scroll {
            return Task::none();
        }
        self.tool_scroll = target;
        operation::scroll_to(App::tool_list_id(), operation::AbsoluteOffset { x: None, y: Some(target) })
    }

    pub(in crate::app) fn tool_key(&mut self, press: &KeyPress) -> Task<Message> {
        use keyboard::Key;
        use keyboard::key::Named;
        if matches!(self.tool, Some(Tool::Preview(_))) {
            return self.preview_key(press);
        }
        if matches!(self.tool, Some(Tool::Sync)) {
            return self.sync_key(press);
        }
        if matches!(self.tool, Some(Tool::Palette(_))) {
            return self.palette_key(press);
        }
        match &press.key {
            Key::Named(Named::Escape) => self.close_tool(),
            Key::Named(Named::Enter) => self.activate_tool_selection(),
            Key::Named(direction @ (Named::ArrowDown | Named::ArrowUp)) => {
                self.move_tool_selection(*direction == Named::ArrowDown);
                return self.reveal_selection();
            }
            _ => {}
        }
        Task::none()
    }

    pub(in crate::app) fn tool_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToolClosed => self.close_tool(),
            Message::HistoryFilterTyped(text) => {
                self.history_focused = true;
                if let Some(state) = self.history.as_mut() {
                    state.set_filter(text);
                }
                self.history_scroll = 0.0;
                return scroll_history_to(0.0);
            }
            Message::HistoryScrolled(offset) => self.history_scroll = offset,
            Message::HistoryRowPressed(row) => self.select_history_row(row),
            Message::HistoryRowActivated(row) => {
                self.select_history_row(row);
                self.show_history_details();
            }
            Message::PreviewScrolled(offset) | Message::SyncScrolled(offset) => self.tool_scroll = offset,
            Message::HistoryDetailsPressed => self.show_history_details(),
            Message::HistoryClearPressed => self.ask_clear_history(),
            Message::BookmarkRowPressed(row) => self.select_tool_row(row),
            Message::BookmarkRowActivated(row) => {
                self.select_tool_row(row);
                self.activate_tool_selection();
            }
            Message::BookmarkGoPressed => self.activate_tool_selection(),
            Message::BookmarkRemovePressed => self.remove_bookmark(),
            message => return self.sync_message(message),
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;

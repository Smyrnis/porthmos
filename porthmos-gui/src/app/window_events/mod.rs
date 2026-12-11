use std::path::PathBuf;

use iced::{Element, Point, Size, Task, window};
use porthmos_core::i18n;

use super::{App, Message};
use crate::shortcuts::KeyPress;
use crate::window_memory::WindowMemory;
use crate::workspace::Workspace;

impl App {
    pub fn with_main_window(mut self, id: window::Id) -> App {
        self.main_window = id;
        self
    }

    pub fn set_window_memory(&mut self, memory: WindowMemory, file: PathBuf) {
        (self.wanted_agent_width, self.wanted_drawer_height) = memory.panels();
        self.window_memory = memory;
        self.window_memory_file = Some(file);
    }

    pub(in crate::app) fn save_window_memory(&self) {
        let Some(file) = &self.window_memory_file else {
            return;
        };
        if let Err(error) = self.window_memory.save(file) {
            tracing::warn!("the window size and position could not be saved: {error:#}");
        }
    }

    #[cfg(test)]
    pub fn main_window(&self) -> window::Id {
        self.main_window
    }

    pub fn is_main(&self, id: window::Id) -> bool {
        id == self.main_window
    }

    pub fn view_of(&self, id: window::Id) -> Element<'_, Message> {
        if self.is_main(id) { crate::view::root(self) } else { crate::view::blank(self) }
    }

    pub fn title_of(&self, _: window::Id) -> String {
        i18n::text("gui.window.main")
    }

    pub(in crate::app) fn window_close_requested(&mut self, id: window::Id) -> Task<Message> {
        if self.is_main(id) { self.request_close() } else { window::close(id) }
    }

    pub(in crate::app) fn window_key(&mut self, id: window::Id, press: KeyPress) -> Task<Message> {
        if !self.is_main(id) {
            return Task::none();
        }
        let escape = iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
        if std::mem::take(&mut self.agent.escaped) && press.key == escape {
            return Task::none();
        }
        self.handle(Message::KeyPressed(press))
    }

    pub(in crate::app) fn captured_escape(&mut self, id: window::Id, press: KeyPress) -> Task<Message> {
        if self.terminal_has_keys() {
            return Task::none();
        }
        let tool_view =
            matches!(self.workspace, Workspace::Health(_) | Workspace::Logs | Workspace::Keys | Workspace::Snippets);
        if tool_view && self.tool.is_none() && self.modals.is_empty() {
            self.agent.escaped = false;
            return Task::none();
        }
        self.window_key(id, press)
    }

    pub(in crate::app) fn window_sized(&mut self, id: window::Id, size: Size) -> Task<Message> {
        if !self.is_main(id) {
            return Task::none();
        }
        self.window_size = size;
        window::is_maximized(id).map(move |maximized| Message::WindowSizeSettled(id, size, maximized))
    }

    pub(in crate::app) fn window_moved(&mut self, id: window::Id, position: Point) -> Task<Message> {
        if !self.is_main(id) {
            return Task::none();
        }
        window::is_maximized(id).map(move |maximized| Message::WindowMoveSettled(id, position, maximized))
    }

    pub(in crate::app) fn window_size_settled(&mut self, id: window::Id, size: Size, maximized: bool) {
        if !self.is_main(id) {
            return;
        }
        self.window_memory.maximized(maximized);
        if !maximized {
            self.window_memory.resized(size);
        }
    }

    pub(in crate::app) fn window_move_settled(&mut self, id: window::Id, position: Point, maximized: bool) {
        if !self.is_main(id) {
            return;
        }
        self.window_memory.maximized(maximized);
        if !maximized {
            self.window_memory.moved(position);
        }
    }
}

#[cfg(test)]
mod tests;

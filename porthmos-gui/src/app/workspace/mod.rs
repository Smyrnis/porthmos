use crate::history_view::HistoryState;
use iced::Task;
use porthmos_core::Command;

use super::{App, Message};
use crate::geometry::{Frame, agent_needs, frame};
use crate::view::rail::Rail;
use crate::workspace::{HealthSection, Workspace};

impl App {
    pub fn workspace(&self) -> Workspace {
        self.workspace
    }

    pub fn frame(&self) -> Frame {
        frame(self.window_size, self.has_sub_navigation(), self.agent_open(), self.wanted_agent_width)
    }

    pub(in crate::app) fn agent_fits(&self) -> Result<(), f32> {
        let with_agent = frame(self.window_size, self.has_sub_navigation(), true, self.wanted_agent_width);
        if with_agent.agent > 0.0 { Ok(()) } else { Err(agent_needs(with_agent.side)) }
    }

    fn has_sub_navigation(&self) -> bool {
        !matches!(Rail::of(self.workspace), None | Some(Rail::Files))
    }

    pub(in crate::app) fn show_activity(&mut self) {
        self.show_view(Workspace::Transfers);
        self.queue.reopened();
        self.history.get_or_insert_with(|| HistoryState::new(Vec::new()));
        self.history_scroll = 0.0;
        self.core.send(Command::ListHistory);
    }

    pub fn set_workspace(&mut self, next: Workspace) {
        if self.workspace == next {
            return;
        }
        self.dismiss_inline_editors();
        self.cancel_drag();
        match self.workspace {
            Workspace::Settings => self.leave_settings(),
            Workspace::Search => self.drop_search(),
            _ => {}
        }
        self.workspace = next;
    }

    pub(in crate::app) fn show_view(&mut self, next: Workspace) {
        self.set_workspace(next);
        self.drawer.focused = false;
        self.history_focused = false;
    }

    pub(in crate::app) fn show_health_section(&mut self, section: HealthSection) {
        self.show_view(Workspace::Health(section));
    }

    pub(in crate::app) fn keep_bottom_panel_on_screen(&mut self) {
        if !self.workspace.shows_bottom_panel() {
            self.set_workspace(Workspace::Files);
        }
    }

    pub(in crate::app) fn rail_chosen(&mut self, rail: Rail) -> Task<Message> {
        if !self.modals.is_empty() || self.closing || Rail::of(self.workspace) == Some(rail) {
            return Task::none();
        }
        self.perform(rail.action())
    }
}

#[cfg(test)]
mod tests;

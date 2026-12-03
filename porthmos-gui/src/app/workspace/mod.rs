use iced::Task;

use super::{App, Message};
use crate::geometry::{Frame, agent_needs, frame};
use crate::view::rail::Rail;
use crate::workspace::{HealthSection, Workspace};

impl App {
    pub fn workspace(&self) -> Workspace {
        self.workspace
    }

    pub fn side_wanted(&self) -> bool {
        self.side_wanted
    }

    pub fn frame(&self) -> Frame {
        frame(self.window_size, self.workspace.side_wish(self.side_wanted), self.agent_open())
    }

    pub(in crate::app) fn agent_fits(&self) -> Result<(), f32> {
        let wish = self.workspace.side_wish(self.side_wanted);
        let with_agent = frame(self.window_size, wish, true);
        if with_agent.agent > 0.0 { Ok(()) } else { Err(agent_needs(with_agent.side)) }
    }

    pub fn set_workspace(&mut self, next: Workspace) {
        if self.workspace == next {
            return;
        }
        self.dismiss_inline_editors();
        self.cancel_drag();
        match self.workspace {
            Workspace::Settings => self.settings_state = None,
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
        if !self.workspace.shows_tabs() {
            self.set_workspace(Workspace::Files);
        }
    }

    pub(in crate::app) fn toggle_side(&mut self) {
        self.side_wanted = !self.side_wanted;
    }

    pub(in crate::app) fn rail_chosen(&mut self, rail: Rail) -> Task<Message> {
        if !self.modals.is_empty() || self.closing {
            return Task::none();
        }
        if rail == Rail::Health && rail.shows(self.workspace) {
            return Task::none();
        }
        if matches!(rail, Rail::Files | Rail::Terminal | Rail::Tunnels) {
            self.set_workspace(Workspace::Files);
        }
        if let Some(action) = rail.action() {
            return self.perform(action);
        }
        if self.drawer.active_pane().is_some() || !self.drawer.wanted.is_empty() {
            self.focus_terminal();
        } else {
            self.request_terminal_on(self.active);
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;

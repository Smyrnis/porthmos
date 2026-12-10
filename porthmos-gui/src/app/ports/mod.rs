use std::time::Duration;

use iced::Subscription;
use porthmos_core::{Command, PortsState as PortsEvent, RefreshTab, SessionId};

use super::{App, Message};
use crate::refresh;
use crate::workspace::{HealthSection, Workspace};

impl App {
    pub fn ports(&self) -> &crate::ports_view::PortsState {
        &self.ports
    }

    fn ports_visible(&self) -> bool {
        self.workspace == Workspace::Health(HealthSection::Ports)
    }

    pub(in crate::app) fn show_ports(&mut self) {
        self.show_health_section(HealthSection::Ports);
    }

    pub(in crate::app) fn sync_ports(&mut self) {
        let wanted = if self.ports_visible() { self.health_target() } else { None };
        if wanted == self.ports.started {
            return;
        }
        if let Some(old) = self.ports.started.take() {
            self.core.send(Command::StopPorts { session: old });
        }
        match wanted {
            Some(session) => {
                self.ports.begin(session);
                self.core.send(Command::StartPorts { session });
                self.ports.started = Some(session);
            }
            None => self.ports.clear(),
        }
    }

    pub(in crate::app) fn ports_arrived(&mut self, session: SessionId, state: PortsEvent) {
        self.ports.apply(session, state);
    }

    pub(in crate::app) fn ports_refresh(&mut self) {
        if let Some(session) = self.ports.started {
            self.core.send(Command::RefreshPorts { session });
        }
    }

    pub(in crate::app) fn port_check_requested(&mut self) {
        let Some(port) = self.ports.selected_socket().and_then(|socket| crate::ports_view::port_of(&socket.local))
        else {
            return;
        };
        let checks = &mut self.ports.checks;
        checks.kind = porthmos_core::CheckKind::Port;
        checks.host = "127.0.0.1".to_string();
        checks.port = port.to_string();
        self.ports.pane = crate::ports_view::PortsPane::Checks;
        self.check_requested();
    }

    pub(in crate::app) fn port_tunnel_requested(&mut self) {
        let Some(port) = self.ports.selected_socket().and_then(|socket| crate::ports_view::port_of(&socket.local))
        else {
            return;
        };
        let Some(connection) =
            self.health_target().and_then(|id| self.sessions.by_id(id)).map(|session| session.name.clone())
        else {
            return;
        };
        self.tunnel_form_requested(None);
        if let Some(crate::modal::Modal::Tunnel { draft, .. }) = self.modals.front_mut() {
            draft.name = format!("{connection}-{port}");
            draft.connection = connection;
            draft.target_host = "127.0.0.1".to_string();
            draft.target_port = port.to_string();
            draft.listen_port = port.to_string();
        }
    }

    pub(in crate::app) fn port_copy_requested(&mut self) -> iced::Task<Message> {
        match self.ports.selected_socket() {
            Some(socket) => iced::clipboard::write(socket.local.clone()),
            None => iced::Task::none(),
        }
    }

    pub(in crate::app) fn check_requested(&mut self) {
        let Some(session) = self.ports.started else {
            return;
        };
        if let Some(check) = self.ports.checks.start() {
            self.core.send(Command::CheckConnectivity { session, check });
        }
    }

    pub(in crate::app) fn ports_tick(&mut self) {
        if self.ports_visible() {
            self.ports_refresh();
        }
    }

    pub fn ports_tick_interval(&self) -> Option<Duration> {
        if !self.ports_visible() || self.ports.started.is_none() {
            return None;
        }
        refresh::tick_interval(refresh::setting(&self.gui_settings.refresh, RefreshTab::Ports), self.ports.failing())
    }

    pub(in crate::app) fn ports_subscription(&self) -> Subscription<Message> {
        match self.ports_tick_interval() {
            Some(interval) => iced::time::every(interval).map(|_| Message::RefreshTick(RefreshTab::Ports)),
            None => Subscription::none(),
        }
    }
}

#[cfg(test)]
mod tests;

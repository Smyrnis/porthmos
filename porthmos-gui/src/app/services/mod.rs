use std::time::Duration;

use iced::Subscription;
use porthmos_core::{Command, Privilege, RefreshTab, ServiceVerb, ServicesState as ServicesEvent, SessionId, UnitName};

use super::{App, Message};
use crate::logs_view::SourceKind;
use crate::modal::Modal;
use crate::refresh;
use crate::services_view::{ActionState, action_state, status_allowed};
use crate::shortcuts::Action;
use crate::workspace::{HealthSection, Workspace};

impl App {
    pub fn services(&self) -> &crate::services_view::ServicesState {
        &self.services
    }

    fn services_visible(&self) -> bool {
        self.workspace == Workspace::Health(HealthSection::Services)
    }

    pub(in crate::app) fn show_services(&mut self) {
        self.show_health_section(HealthSection::Services);
    }

    pub(in crate::app) fn sync_services(&mut self) {
        let wanted = if self.services_visible() { self.health_target() } else { None };
        if wanted == self.services.started {
            return;
        }
        if let Some(old) = self.services.started.take() {
            self.core.send(Command::StopServices { session: old });
        }
        match wanted {
            Some(session) => {
                self.services.begin(session);
                self.core.send(Command::StartServices { session });
                self.services.started = Some(session);
            }
            None => self.services.clear(),
        }
    }

    pub(in crate::app) fn services_arrived(&mut self, session: SessionId, state: ServicesEvent) {
        self.services.apply(session, state);
    }

    pub(in crate::app) fn service_status_arrived(&mut self, session: SessionId, unit: &str, text: String) {
        self.services.status_arrived(session, unit, text);
    }

    pub(in crate::app) fn services_refresh(&mut self) {
        if let Some(session) = self.services.started {
            self.core.send(Command::RefreshServices { session });
        }
    }

    pub(in crate::app) fn services_tick(&mut self) {
        if self.services_visible() {
            self.services_refresh();
        }
    }

    pub fn services_tick_interval(&self) -> Option<Duration> {
        if !self.services_visible() || self.services.started.is_none() {
            return None;
        }
        let setting = refresh::setting(&self.gui_settings.refresh, RefreshTab::Services);
        refresh::tick_interval(setting, self.services.failing())
    }

    pub(in crate::app) fn services_subscription(&self) -> Subscription<Message> {
        match self.services_tick_interval() {
            Some(interval) => iced::time::every(interval).map(|_| Message::RefreshTick(RefreshTab::Services)),
            None => Subscription::none(),
        }
    }

    fn services_selection(&self, verb: Option<ServiceVerb>) -> Option<(SessionId, String, u32)> {
        let session = self.services.started?;
        let Some(ServicesEvent::Snapshot(snapshot)) = &self.services.state else {
            return None;
        };
        let selected = self.services.selected.clone()?;
        let allowed = match verb {
            Some(verb) => action_state(snapshot, Some(&selected), verb) == ActionState::Allowed,
            None => status_allowed(snapshot, Some(&selected)),
        };
        allowed.then_some((session, selected, snapshot.uid))
    }

    pub(in crate::app) fn services_key_ready(&self, action: Action) -> bool {
        let Some(ServicesEvent::Snapshot(snapshot)) = &self.services.state else {
            return false;
        };
        if !self.services_visible() {
            return false;
        }
        match action {
            Action::RestartService => {
                action_state(snapshot, self.services.selected.as_deref(), ServiceVerb::Restart) == ActionState::Allowed
            }
            _ => crate::view::services::logs_press(&self.services, snapshot.init).0.is_some(),
        }
    }

    pub(in crate::app) fn page_key(&mut self, action: Action) -> Option<iced::Task<Message>> {
        use Action::*;
        let on_services = self.services_visible();
        let on_overview = self.workspace == Workspace::Health(HealthSection::Overview);
        let task = match action {
            RestartService | ShowServiceLogs => {
                if self.services_key_ready(action) {
                    if action == RestartService {
                        self.service_action_requested(ServiceVerb::Restart);
                    } else {
                        self.service_logs_requested();
                    }
                }
                iced::Task::none()
            }
            MoveUp | MoveDown if on_services => {
                let step = if action == MoveUp { -1 } else { 1 };
                if let Some(ServicesEvent::Snapshot(snapshot)) = &self.services.state
                    && let Some(next) = crate::services_view::selected_after(&self.services, snapshot, step)
                    && self.services.selected.as_deref() != Some(next.as_str())
                {
                    self.services.select(next);
                }
                iced::Task::none()
            }
            Open if on_services => {
                self.service_status_requested();
                iced::Task::none()
            }
            Open if self.workspace == Workspace::Health(HealthSection::Ports) => {
                if self.ports.pane == crate::ports_view::PortsPane::Listening {
                    self.port_check_requested();
                }
                iced::Task::none()
            }
            Delete if on_overview => {
                self.health_signal_requested(porthmos_core::ProcessSignal::Terminate);
                iced::Task::none()
            }
            _ => return None,
        };
        Some(task)
    }

    pub(in crate::app) fn service_action_requested(&mut self, verb: ServiceVerb) {
        if let Some((session, unit, uid)) = self.services_selection(Some(verb)) {
            self.modals.push(Modal::ConfirmServiceAction { session, unit, verb, privilege: Privilege::for_uid(uid) });
        }
    }

    pub(in crate::app) fn service_logs_requested(&mut self) {
        let Some(unit) = self.services.selected.clone().filter(|name| UnitName::new(name).is_some()) else {
            return;
        };
        if let Some(index) = self.health_target().and_then(|session| self.logs.following(&unit, session)) {
            self.logs.select(index);
            self.show_logs();
            return;
        }
        if !self.logs_tab_for_new_source() {
            return;
        }
        let tab = self.logs.active_mut();
        tab.kind = SourceKind::Journal;
        tab.unit = unit;
        self.show_logs();
        self.logs_start();
    }

    pub(in crate::app) fn service_status_requested(&mut self) {
        if let Some((session, unit, _)) = self.services_selection(None) {
            self.services.status_requested(&unit);
            self.core.send(Command::ServiceStatus { session, unit });
        }
    }
}

#[cfg(test)]
mod tests;

use porthmos_core::i18n::label as tr;
use porthmos_core::{
    Command, ContainerDetails, ContainerRef, ContainerVerb, ContainersState as ContainersEvent, Message as CoreMessage,
    SessionId,
};

use super::App;
use crate::containers_view::{ContainersState, action_blocked, logs_blocked, shell_blocked};
use crate::drawer::DrawerView;
use crate::logs_view::{ContainerSource, SourceKind};
use crate::modal::Modal;

impl App {
    pub fn containers(&self) -> &ContainersState {
        &self.containers
    }

    pub fn containers_tab_label(&self) -> String {
        tr("Containers")
    }

    pub(in crate::app) fn show_containers(&mut self) {
        self.dismiss_inline_editors();
        self.drawer.view = DrawerView::Containers;
        self.drawer.open = true;
        self.drawer.focused = false;
    }

    pub(in crate::app) fn sync_containers(&mut self) {
        let visible = self.drawer.open && self.drawer.view == DrawerView::Containers;
        let wanted = if visible { self.health_target() } else { None };
        if wanted == self.containers.started {
            return;
        }
        if let Some(old) = self.containers.started.take() {
            self.core.send(Command::StopContainers { session: old });
        }
        match wanted {
            Some(session) => {
                self.containers.begin(session);
                self.core.send(Command::StartContainers { session });
                self.containers.started = Some(session);
            }
            None => self.containers.clear(),
        }
    }

    fn read_details(&mut self, container: Option<ContainerRef>) {
        if let (Some(session), Some(container)) = (self.containers.started, container) {
            self.core.send(Command::ContainerDetails { session, container });
        }
    }

    pub(in crate::app) fn containers_arrived(&mut self, session: SessionId, state: ContainersEvent) {
        let again = self.containers.apply(session, state);
        self.read_details(again);
    }

    pub(in crate::app) fn container_details_arrived(
        &mut self, session: SessionId, container: ContainerRef, details: Result<Box<ContainerDetails>, CoreMessage>,
    ) {
        let details = details.map_err(|message| message.to_string());
        self.containers.details_arrived(session, container, details);
    }

    pub(in crate::app) fn containers_refresh(&mut self) {
        if let Some(session) = self.containers.started {
            self.core.send(Command::RefreshContainers { session });
        }
    }

    pub(in crate::app) fn container_selected(&mut self, container: ContainerRef) {
        let wanted = self.containers.select(container);
        if !self.containers.failing() {
            self.read_details(wanted);
        }
    }

    fn selected_for(&self, blocked: Option<String>) -> Option<(SessionId, ContainerSource)> {
        if blocked.is_some() {
            return None;
        }
        let session = self.containers.started?;
        let privilege = self.containers.snapshot()?.privilege;
        let selected = self.containers.selected_container()?;
        Some((session, ContainerSource { container: selected.id.clone(), privilege, name: selected.name.clone() }))
    }

    pub(in crate::app) fn container_logs_requested(&mut self) {
        let Some((session, source)) = self.selected_for(logs_blocked(&self.containers)) else {
            return;
        };
        if let Some(index) = self.logs.following_container(&source.container, session) {
            self.logs.select(index);
            self.show_logs();
            return;
        }
        if !self.logs_tab_for_new_source() {
            return;
        }
        let tab = self.logs.active_mut();
        tab.kind = SourceKind::Container;
        tab.container = Some(source);
        self.show_logs();
        self.logs_start();
    }

    pub(in crate::app) fn container_shell_requested(&mut self) {
        let Some((session, source)) = self.selected_for(shell_blocked(&self.containers)) else {
            return;
        };
        self.open_container_shell(session, source.container);
    }

    pub(in crate::app) fn container_action_requested(&mut self, verb: ContainerVerb) {
        let Some(session) = self.containers.started else {
            return;
        };
        if action_blocked(&self.containers, verb).is_some() {
            return;
        }
        let (Some(snapshot), Some(container)) = (self.containers.snapshot(), self.containers.selected_container())
        else {
            return;
        };
        let privilege = snapshot.privilege;
        let (container, name) = (container.id.clone(), container.name.clone());
        self.modals.push(Modal::ConfirmContainerAction { session, container, name, verb, privilege });
    }
}

#[cfg(test)]
mod tests;

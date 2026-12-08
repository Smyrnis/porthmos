use std::time::Duration;

use iced::Subscription;
use porthmos_core::{
    Command, ContainerDetails, ContainerRef, ContainerStat, ContainerVerb, ContainersState as ContainersEvent,
    Message as CoreMessage, ResourceKind, ResourceList, ResourceRef, ResourceVerb, SessionId,
};

use super::{App, Message};
use crate::containers_view::{ContainersState, action_blocked, logs_blocked, shell_blocked};
use crate::logs_view::{ContainerSource, SourceKind};
use crate::modal::Modal;
use crate::workspace::{HealthSection, Workspace};

const STATS_TICK: Duration = Duration::from_secs(5);

impl App {
    pub fn containers(&self) -> &ContainersState {
        &self.containers
    }

    pub(in crate::app) fn show_containers(&mut self) {
        self.show_health_section(HealthSection::Containers);
    }

    pub(in crate::app) fn sync_containers(&mut self) {
        let visible = self.workspace == Workspace::Health(HealthSection::Containers);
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
                self.list_docker();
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
        let first = self.containers.snapshot().is_none();
        let again = self.containers.apply(session, state);
        self.read_details(again);
        if first {
            self.container_stats_tick();
        }
    }

    pub(in crate::app) fn container_details_arrived(
        &mut self, session: SessionId, container: ContainerRef, details: Result<Box<ContainerDetails>, CoreMessage>,
    ) {
        let details = details.map_err(|message| message.to_string());
        self.containers.details_arrived(session, container, details);
    }

    pub(in crate::app) fn containers_refresh(&mut self) {
        if self.containers.docker.kind.is_some() {
            self.list_docker();
        } else if let Some(session) = self.containers.started {
            self.core.send(Command::RefreshContainers { session });
        }
    }

    fn list_docker(&mut self) {
        if let (Some(session), Some(kind)) = (self.containers.started, self.containers.docker.kind) {
            self.core.send(Command::ListDocker { session, kind });
        }
    }

    fn read_docker_details(&mut self, reference: Option<ResourceRef>) {
        if let (Some(session), Some(kind), Some(reference)) =
            (self.containers.started, self.containers.docker.kind, reference)
            && kind != ResourceKind::Projects
        {
            self.core.send(Command::DockerDetails { session, kind, reference });
        }
    }

    pub(in crate::app) fn docker_view_chosen(&mut self, kind: Option<ResourceKind>) {
        if self.containers.docker.kind == kind {
            return;
        }
        self.containers.docker.choose(kind);
        self.containers.filter.clear();
        match kind {
            Some(_) => self.list_docker(),
            None => self.containers_refresh(),
        }
    }

    pub(in crate::app) fn docker_arrived(
        &mut self, session: SessionId, kind: ResourceKind, list: Result<Box<ResourceList>, CoreMessage>,
    ) {
        let list = list.map_err(|message| message.to_string());
        let again = self.containers.docker.apply(session, kind, list);
        self.read_docker_details(again);
    }

    pub(in crate::app) fn docker_selected(&mut self, reference: ResourceRef) {
        let wanted = self.containers.docker.select(reference);
        self.read_docker_details(wanted);
    }

    pub(in crate::app) fn docker_action_requested(&mut self, verb: ResourceVerb) {
        let pane = &self.containers.docker;
        if pane.blocked(verb).is_some() {
            return;
        }
        let (Some(session), Some(kind), Some(resource), Some(Ok(list))) =
            (self.containers.started, pane.kind, pane.selected_resource(), pane.list())
        else {
            return;
        };
        let (reference, name, privilege) = (resource.reference.clone(), resource.name.clone(), list.privilege);
        self.modals.push(Modal::ConfirmDockerAction { session, kind, reference, name, verb, privilege });
    }

    pub(in crate::app) fn docker_prune_requested(&mut self) {
        let pane = &self.containers.docker;
        if let (Some(session), Some(kind), Some(Ok(list))) = (self.containers.started, pane.kind, pane.list()) {
            let privilege = list.privilege;
            self.modals.push(Modal::ConfirmDockerPrune { session, kind, privilege });
        }
    }

    pub(in crate::app) fn docker_input_requested(&mut self) {
        let pane = &self.containers.docker;
        if let (Some(session), Some(kind)) = (self.containers.started, pane.kind) {
            self.modals.push(Modal::DockerInput { session, kind, text: String::new(), error: None });
        }
    }

    pub(in crate::app) fn docker_logs_requested(&mut self) {
        let pane = &self.containers.docker;
        let (Some(session), Some(resource), Some(Ok(list))) =
            (self.containers.started, pane.selected_resource(), pane.list())
        else {
            return;
        };
        let Some(project) = ContainerRef::new(resource.reference.as_str()) else {
            return;
        };
        let source = ContainerSource {
            container: project,
            privilege: list.privilege,
            name: resource.name.clone(),
            compose: true,
        };
        self.follow_container(session, source);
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
        let source =
            ContainerSource { container: selected.id.clone(), privilege, name: selected.name.clone(), compose: false };
        Some((session, source))
    }

    pub(in crate::app) fn container_logs_requested(&mut self) {
        let Some((session, source)) = self.selected_for(logs_blocked(&self.containers)) else {
            return;
        };
        self.follow_container(session, source);
    }

    fn follow_container(&mut self, session: SessionId, source: ContainerSource) {
        if let Some(index) = self.logs.following_container(&source, session) {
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

    pub(in crate::app) fn container_files_requested(&mut self) {
        let Some((session, source)) = self.selected_for(shell_blocked(&self.containers)) else {
            return;
        };
        self.core.send(Command::OpenContainerFiles { session, container: source.container });
    }

    fn stats_session(&self) -> Option<SessionId> {
        let shown = self.workspace == Workspace::Health(HealthSection::Containers)
            && self.containers.docker.kind.is_none()
            && !self.containers.failing()
            && self.containers.snapshot().is_some();
        self.containers.started.filter(|_| shown)
    }

    pub(in crate::app) fn container_stats_tick(&mut self) {
        if let Some(session) = self.stats_session() {
            self.core.send(Command::ContainerStats { session });
        }
    }

    pub(in crate::app) fn container_stats_arrived(&mut self, session: SessionId, stats: Vec<ContainerStat>) {
        if self.containers.session == Some(session) {
            self.containers.stats = stats;
        }
    }

    pub(in crate::app) fn containers_subscription(&self) -> Subscription<Message> {
        match self.stats_session() {
            Some(_) => iced::time::every(STATS_TICK).map(|_| Message::ContainerStatsTick),
            None => Subscription::none(),
        }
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

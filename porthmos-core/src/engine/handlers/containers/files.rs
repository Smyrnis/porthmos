use std::{sync::Arc, time::Duration};

use porthmos_monitor::{
    ContainerRef, ContainerStat, ContainerState, POLL_TIMEOUT, Privilege, parse_stats, stats_command,
};
use porthmos_vfs::{CommandRunner, FileSystem};
use tokio::time::timeout;

use super::super::super::{Engine, Event, Internal, LiveSession, Location, SessionId};
use crate::{Message, Severity, containerfs::ContainerFs, i18n, tasks::Scope};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

async fn stats(runner: Arc<dyn CommandRunner>, privilege: Privilege) -> Vec<ContainerStat> {
    match timeout(POLL_TIMEOUT, runner.run(&stats_command(privilege))).await {
        Ok(Ok(output)) if output.status == Some(0) => parse_stats(&output.stdout),
        _ => Vec::new(),
    }
}

impl Engine {
    pub(crate) fn container_stats(&mut self, session: SessionId) {
        let privilege = self.containers_run.slot(session).and_then(|slot| slot.latest.as_ref()).map(|at| at.privilege);
        let runner = self.book.sessions.get(&session).and_then(|live| live.fs.runner());
        let (Some(privilege), Some(runner)) = (privilege, runner) else {
            return;
        };
        if !self.stats_waiting.insert(session) {
            return;
        }
        let internal = self.internal.clone();
        self.tasks.spawn("container-stats", Scope::Session(session), move |_| async move {
            let stats = stats(runner, privilege).await;
            let _ = internal.send(Internal::ContainerStats { session, stats });
        });
    }

    pub(crate) fn container_stats_ready(&mut self, session: SessionId, stats: Vec<ContainerStat>) {
        self.stats_waiting.remove(&session);
        if self.containers_run.has(session) {
            self.emit(Event::ContainerStats { session, stats });
        }
    }

    pub(crate) fn open_container_files(&mut self, session: SessionId, wanted: &ContainerRef) {
        let found = self.find_container(session, wanted);
        let parent = self.book.sessions.get(&session);
        let runner = parent.and_then(|live| live.fs.runner());
        let (Some((container, privilege)), Some(parent), Some(runner)) = (found, parent, runner) else {
            self.report(Severity::Warning, i18n::text("containers.unknown"));
            return;
        };
        if container.state != ContainerState::Running {
            let name = [("name", container.name.as_str())];
            self.report(Severity::Warning, i18n::text_with("containers.not_possible", &name));
            return;
        }
        let name = format!("{} @ {}", container.name, parent.name);
        let open = self
            .book
            .sessions
            .iter()
            .find(|(id, live)| self.book.container_sessions.get(*id) == Some(&session) && live.name == name);
        if let Some((&child, _)) = open {
            self.emit(Event::Connected { session: child, name, shell_available: false });
            self.emit(Event::ContainerFilesOpened { session: child });
            return;
        }
        let fs = ContainerFs::new(runner, container.id, privilege);
        let internal = self.internal.clone();
        self.tasks.spawn("container-files", Scope::Session(session), move |_| async move {
            let opened = match timeout(PROBE_TIMEOUT, fs.probe()).await {
                Ok(Ok(())) => Ok(Arc::new(fs) as Arc<dyn FileSystem>),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Err(i18n::text("containers.reason_timeout")),
            };
            let opened = opened.map_err(|reason| {
                let args = [("name", container.name.as_str()), ("reason", reason.as_str())];
                Message::new(i18n::text_with("containers.files_failed", &args))
            });
            let _ = internal.send(Internal::ContainerFiles { parent: session, name, opened });
        });
    }

    pub(crate) fn container_files_ready(
        &mut self, parent: SessionId, name: String, opened: Result<Arc<dyn FileSystem>, Message>,
    ) {
        let Some(live) = self.book.sessions.get(&parent) else {
            return;
        };
        let fs = match opened {
            Ok(fs) => fs,
            Err(message) => {
                self.report(Severity::Error, message);
                return;
            }
        };
        let (entry, protocol) = (live.entry.clone(), live.protocol.clone());
        let child = self.book.allocate_id();
        self.book.container_sessions.insert(child, parent);
        self.book.container_names.insert(name.clone());
        self.book.sessions.insert(child, LiveSession { name: name.clone(), entry, protocol, fs });
        self.emit(Event::Connected { session: child, name, shell_available: false });
        self.emit_capabilities(child);
        self.emit(Event::ContainerFilesOpened { session: child });
        self.list(Location::Session(child), None);
    }

    pub(crate) fn close_containers_of(&mut self, parent: SessionId) {
        let children: Vec<SessionId> = self
            .book
            .sessions
            .keys()
            .copied()
            .filter(|id| self.book.container_sessions.get(id) == Some(&parent))
            .collect();
        for child in children {
            self.disconnect(child);
        }
    }
}

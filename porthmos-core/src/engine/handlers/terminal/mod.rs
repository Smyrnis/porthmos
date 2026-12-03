use std::sync::Arc;

use porthmos_monitor::{ContainerRef, ContainerState, shell_command};
use porthmos_vfs::{FileSystem, ShellSize};

use crate::{
    Handover, Message,
    engine::{Engine, Event, SessionId, TerminalId},
    error, i18n,
    tasks::Scope,
};

const TERMINAL_TYPE: &str = "xterm-256color";

impl Engine {
    fn refuse_terminal(&self, id: TerminalId, text: String) {
        self.emit(Event::TerminalOpenFailed { id, message: Message::from(text) });
    }

    fn terminal_filesystem(&self, id: TerminalId, session: SessionId) -> Option<Arc<dyn FileSystem>> {
        let found = self.book.sessions.get(&session).map(|live| live.fs.clone());
        if found.is_none() {
            self.refuse_terminal(id, i18n::text("common.session_disconnected"));
        }
        found
    }

    fn start_terminal(&mut self, id: TerminalId, session: SessionId, size: ShellSize, command: Option<String>) {
        let Some(fs) = self.terminal_filesystem(id, session) else {
            return;
        };
        let events = self.events.clone();
        self.tasks.spawn("terminal", Scope::Background, move |_| async move {
            let opened = match &command {
                Some(command) => fs.open_command(command, TERMINAL_TYPE, size).await,
                None => fs.open_shell(TERMINAL_TYPE, size, &[]).await,
            };
            let event = match opened {
                Ok(stream) => Event::TerminalOpened { id, session, stream: Handover::new(stream) },
                Err(err) => Event::TerminalOpenFailed {
                    id,
                    message: error::failure_report(i18n::text("connection.terminal_failed"), &err),
                },
            };
            let _ = events.send(event);
        });
    }

    pub(crate) fn open_terminal(&mut self, id: TerminalId, session: SessionId, size: ShellSize) {
        self.start_terminal(id, session, size, None);
    }

    pub(crate) fn open_container_shell(
        &mut self, id: TerminalId, session: SessionId, wanted: &ContainerRef, size: ShellSize,
    ) {
        if self.terminal_filesystem(id, session).is_none() {
            return;
        }
        let Some((container, privilege)) = self.find_container(session, wanted) else {
            return self.refuse_terminal(id, i18n::text("containers.unknown"));
        };
        if container.state != ContainerState::Running {
            return self.refuse_terminal(id, i18n::text_with("containers.not_running", &[("name", &container.name)]));
        }
        let command = shell_command(&container.id, privilege);
        self.start_terminal(id, session, size, Some(command));
    }
}

#[cfg(test)]
mod tests;

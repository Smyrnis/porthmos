use crate::i18n;
use std::sync::Arc;

use porthmos_vfs::{ErrorKind, FileSystem, OptionKind, Protocol, ShellInvocation, Target, VfsPath};

use super::{
    super::{
        Engine, Event, Internal, LiveSession, SessionId,
        prompter::{EnginePrompter, TypedPassword},
    },
    profiles::{SecretOwner, profile_account, ssh_account},
};
use crate::{
    ConnectionState, Message, Severity, connect_failure_message,
    profiles::{ConnectionEntry, ConnectionSource, PASSWORD_MARKER},
    secrets::Secrets,
    tasks::Scope,
};

pub(crate) fn secret_account(entry: &ConnectionEntry) -> String {
    match entry.source {
        ConnectionSource::SshConfig => ssh_account(&entry.name),
        _ => profile_account(&entry.name, PASSWORD_MARKER),
    }
}

fn secret_option_keys(protocol: &dyn Protocol, entry: &ConnectionEntry) -> Vec<&'static str> {
    if entry.source == ConnectionSource::SshConfig {
        return Vec::new();
    }
    protocol
        .connection_form()
        .options
        .iter()
        .filter(|field| field.kind == OptionKind::Secret)
        .map(|field| field.key)
        .collect()
}

fn bare_target(entry: &ConnectionEntry, secret_keys: &[&str]) -> Target {
    let mut target = entry.target();
    target.password = None;
    target.options.retain(|key, _| !secret_keys.contains(&key.as_str()));
    target
}

async fn secured_target(entry: &ConnectionEntry, secret_keys: &[&'static str], secrets: &Secrets) -> Target {
    let mut target = bare_target(entry, secret_keys);
    target.password =
        secrets.lookup(&secret_account(entry), entry.saved_password).await.map(|secret| secret.to_string());
    for key in secret_keys {
        let saved = entry.in_keyring.iter().any(|marker| marker == key);
        if let Some(secret) = secrets.lookup(&profile_account(&entry.name, key), saved).await {
            target.options.insert(key.to_string(), secret.to_string());
        }
    }
    target
}

impl Engine {
    fn emit_connected(&self, session: u64, name: String, shell_available: bool) {
        self.publish_connection_state(&name, ConnectionState::Connected);
        self.emit(Event::Connected { session, name, shell_available });
        self.emit_capabilities(session);
    }

    pub(crate) fn emit_capabilities(&self, session: SessionId) {
        let Some(live) = self.book.sessions.get(&session) else {
            return;
        };
        let (preserves_times, embedded_shell) = (live.fs.can_set_modified(), live.fs.can_open_shell());
        let can_exec = live.fs.runner().is_some();
        self.emit(Event::SessionCapabilities { session, preserves_times, embedded_shell, can_exec });
    }

    pub(crate) fn connect(&mut self, profile: &str) {
        let open = self
            .book
            .sessions
            .iter()
            .find(|(id, live)| live.name == profile && !self.book.container_sessions.contains_key(id));
        if let Some((&session, live)) = open {
            let name = live.name.clone();
            let shell_available = self.shell_target(session).is_some_and(|target| {
                self.book.sessions[&session].protocol.shell_command(&target, &self.host.env).is_some()
            });
            self.emit_connected(session, name, shell_available);
            return;
        }
        if self.book.connecting.contains(profile) {
            return;
        }

        let entries = match self.all_profiles() {
            Ok(entries) => entries,
            Err(err) => {
                self.report(Severity::Error, format!("{err:#}"));
                return;
            }
        };
        let named = |entry: &&ConnectionEntry| entry.name == profile;
        let entry = entries.iter().filter(named).find(|entry| !entry.source.is_orphan_labels()).cloned();
        let Some(entry) = entry else {
            if entries.iter().filter(named).any(|entry| entry.source == ConnectionSource::MissingSshHost) {
                self.connect_failed(
                    profile.to_string(),
                    i18n::text_with("connection.no_longer_in_ssh_config", &[("name", profile)]),
                );
                return;
            }
            self.connect_failed(profile.to_string(), i18n::text_with("connection.not_saved", &[("name", profile)]));
            return;
        };
        let Some(protocol) = self.host.protocols.iter().find(|protocol| protocol.id() == entry.protocol).cloned()
        else {
            self.connect_failed(
                entry.name.clone(),
                i18n::text_with("connection.protocol_missing", &[("protocol", &entry.protocol), ("name", &entry.name)]),
            );
            return;
        };

        self.publish_connection_state(&entry.name, ConnectionState::Connecting);
        self.emit(Event::Connecting { name: entry.name.clone() });
        self.book.connecting.insert(entry.name.clone());
        let secret_keys = secret_option_keys(protocol.as_ref(), &entry);
        let internal = self.internal.clone();
        let mut prompter =
            EnginePrompter { questions: self.questions.clone(), events: self.events.clone(), typed: None };
        let secrets = self.secrets.clone();
        self.tasks.spawn("connect", Scope::Background, move |_| async move {
            let target = secured_target(&entry, &secret_keys, &secrets).await;
            let done = match protocol.connect(&target, &mut prompter).await {
                Ok(fs) => Internal::Connected { entry, protocol, fs, typed: prompter.typed.take() },
                Err(err) => {
                    tracing::debug!("{err:?}");
                    tracing::warn!("connecting to {}: {err}", entry.name);
                    let message = connect_failure_message(&err, &entry.name, protocol.display_name());
                    let retryable =
                        !matches!(err.kind(), ErrorKind::Cancelled | ErrorKind::Auth | ErrorKind::AuthRejected);
                    Internal::ConnectFailed { name: entry.name, message, retryable }
                }
            };
            let _ = internal.send(done);
        });
    }

    pub(crate) fn finish_connect(
        &mut self, entry: ConnectionEntry, protocol: Arc<dyn Protocol>, fs: Arc<dyn FileSystem>,
        typed: Option<TypedPassword>,
    ) {
        self.book.connecting.remove(&entry.name);
        self.reconnect_succeeded(&entry.name);
        if let Some(typed) = typed {
            self.keep_typed_password(&entry, typed);
        }
        let session = self.book.allocate_id();
        let name = entry.name.clone();
        self.book.sessions.insert(session, LiveSession { name: name.clone(), entry, protocol, fs });
        let shell_available = self.shell_target(session).is_some_and(|target| {
            self.book.sessions[&session].protocol.shell_command(&target, &self.host.env).is_some()
        });
        self.emit_connected(session, name.clone(), shell_available);
        if self.names_a_live_connection(&name) {
            self.record_use(&name);
        }
        self.open_start_directory(session);
        self.start_health_probe(session);
        self.tunnels_connected(&name);
        self.session_connected(session, &name);
        self.remember_open_connections();
        self.reopen_progressed(&self.book.sessions[&session].name.clone());
        self.snippet_connected(&self.book.sessions[&session].name.clone(), session);
    }

    fn keep_typed_password(&mut self, entry: &ConnectionEntry, typed: TypedPassword) {
        let account = secret_account(entry);
        self.secrets.remember(&account, &typed.secret);
        if !typed.save {
            return;
        }
        let owner = if entry.source == ConnectionSource::SshConfig {
            SecretOwner::SshHost(entry.name.clone())
        } else {
            SecretOwner::Profile(entry.name.clone())
        };
        self.save_typed_password(owner, account, typed.secret);
    }

    pub(crate) fn shell_target(&self, session: SessionId) -> Option<Target> {
        let live = self.book.sessions.get(&session)?;
        if self.book.container_sessions.contains_key(&session) {
            return None;
        }
        let secret_keys = secret_option_keys(live.protocol.as_ref(), &live.entry);
        let mut target = bare_target(&live.entry, &secret_keys);
        target.password = self.secrets.cached(&secret_account(&live.entry)).map(|secret| secret.to_string());
        for key in secret_keys {
            if let Some(secret) = self.secrets.cached(&profile_account(&live.entry.name, key)) {
                target.options.insert(key.to_string(), secret.to_string());
            }
        }
        Some(target)
    }

    pub(crate) fn disconnect(&mut self, session: SessionId) {
        self.close_containers_of(session);
        let Some(live) = self.book.sessions.remove(&session) else {
            return;
        };
        self.stop_health_probe(session);
        self.stop_monitor(session);
        self.stop_ports(session);
        self.stop_checks(session);
        self.stop_services(session);
        self.stop_containers(session);
        self.forget_listed_containers(session);
        self.lose_logs_of(session);
        self.lose_snippets_of(session);
        self.lose_tools_of(session);
        self.lose_agents_of(session);
        self.stop_tunnels_of(session);
        self.session_closed(session);
        let was_lost = self.book.lost_sessions.remove(&session);
        self.keep_folder_for_reconnect(session, &live.name, was_lost);
        self.history.remember_session(session, live.name.clone());

        let affected =
            self.transfers.fail_queued_for_session(session, &Message::from(i18n::text("common.session_disconnected")))
                + self.cancel_session_transfers(session)
                + self.drop_conflict_reviews(|review| review.session_id == session);
        self.drop_sync_plans(|plan| plan.session == session);
        self.stop_properties_of(session);
        self.finish_move_batches_of(session);
        if affected > 0 {
            self.info(i18n::plural("connection.transfers_cancelled", affected));
        }

        self.remember_open_connections();
        self.info(i18n::text_with("connection.disconnected", &[("name", &live.name)]));
        if !self.book.container_sessions.contains_key(&session) {
            self.publish_connection_state(&live.name, ConnectionState::Disconnected);
        }
        self.emit(Event::Disconnected { session, name: live.name });
    }

    pub(crate) fn prepare_local_shell(&mut self, directory: &VfsPath) {
        let invocation = ShellInvocation::local(directory, &self.host.env);
        self.emit(Event::LocalShellReady { invocation });
    }

    pub(crate) fn prepare_shell(&mut self, session: SessionId, directory: Option<VfsPath>) {
        let Some(live) = self.book.sessions.get(&session) else {
            self.report(Severity::Warning, i18n::text("connection.connect_first"));
            return;
        };
        let Some(target) = self.shell_target(session) else {
            return;
        };
        match live.protocol.shell_command(&target, &self.host.env) {
            Some(invocation) => {
                let invocation = match directory {
                    Some(directory) => invocation.starting_in(&directory),
                    None => invocation,
                };
                self.emit(Event::ShellReady { session, invocation });
            }
            None => self.report(Severity::Warning, i18n::text("connection.no_terminal")),
        }
    }
}

#[cfg(test)]
mod tests;

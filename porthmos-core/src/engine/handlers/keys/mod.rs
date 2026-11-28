use std::{path::PathBuf, sync::Arc, time::Duration};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use porthmos_keys::{KeyKind, NameProblem, authorized, local, name_problem, parse_public};
use porthmos_vfs::{CommandOutput, CommandRunner};
use tokio::time::timeout;

use super::{
    super::{Engine, Event, Passphrase},
    first_line,
};
use crate::{Message, Severity, i18n, tasks::Scope};

const REMOTE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_AUTHORIZED_BYTES: usize = 64 * 1024;
const MAX_COMMENT_CHARS: usize = 200;
const READ_COMMAND: &str = r#"if [ -f "$HOME/.ssh/authorized_keys" ]; then cat "$HOME/.ssh/authorized_keys"; fi"#;

pub(crate) fn write_command(text: &str) -> String {
    let encoded = BASE64_STANDARD.encode(text);
    format!(
        "umask 077; d=\"$HOME/.ssh\"; mkdir -p \"$d\" && chmod 700 \"$d\" && t=\"$d/.porthmos.$$\" \
         && printf %s '{encoded}' | base64 -d > \"$t\" && cat \"$t\" > \"$d/authorized_keys\"; s=$?; rm -f \"$t\"; exit $s"
    )
}

fn name_text(problem: NameProblem) -> String {
    let key = match problem {
        NameProblem::Empty => "keys.name.empty",
        NameProblem::TooLong => "keys.name.too_long",
        NameProblem::BadCharacter => "keys.name.bad_character",
        NameProblem::BadStart => "keys.name.bad_start",
        NameProblem::EndsInPub => "keys.name.ends_in_pub",
    };
    i18n::text(key)
}

fn remote_failed(reason: &str) -> Message {
    Message::new(i18n::text_with("keys.remote_failed", &[("reason", reason)]))
}

async fn run_remote(runner: &Arc<dyn CommandRunner>, command: &str) -> Result<CommandOutput, Message> {
    match timeout(REMOTE_TIMEOUT, runner.run(command)).await {
        Err(_) => Err(Message::new(i18n::text("keys.timed_out"))),
        Ok(Err(error)) => Err(remote_failed(&error.to_string())),
        Ok(Ok(output)) if output.status == Some(0) => Ok(output),
        Ok(Ok(output)) => {
            let reason = first_line(&output.stderr).unwrap_or_else(|| i18n::text("keys.no_reason"));
            Err(remote_failed(&reason))
        }
    }
}

async fn read_authorized(runner: &Arc<dyn CommandRunner>) -> Result<String, Message> {
    let output = run_remote(runner, READ_COMMAND).await?;
    if output.stdout.len() > MAX_AUTHORIZED_BYTES {
        return Err(Message::new(i18n::text("keys.too_large")));
    }
    String::from_utf8(output.stdout).map_err(|_| Message::new(i18n::text("keys.not_text")))
}

async fn write_authorized(runner: &Arc<dyn CommandRunner>, text: &str) -> Result<(), Message> {
    if text.len() > MAX_AUTHORIZED_BYTES {
        return Err(Message::new(i18n::text("keys.too_large")));
    }
    run_remote(runner, &write_command(text)).await.map(|_| ())
}

async fn scan_in(directory: PathBuf) -> Vec<local::LocalKey> {
    tokio::task::spawn_blocking(move || local::scan(&directory)).await.unwrap_or_default()
}

impl Engine {
    fn ssh_directory(&self) -> Option<PathBuf> {
        self.host.env.home.as_ref().map(|home| home.join(".ssh"))
    }

    fn key_runner(&self, connection: &str) -> Option<Arc<dyn CommandRunner>> {
        let Some(session) = self.session_for(connection) else {
            self.report(Severity::Warning, i18n::text("connection.connect_first"));
            return None;
        };
        let runner = self.book.sessions[&session].fs.runner();
        if runner.is_none() {
            self.report(Severity::Warning, i18n::text_with("keys.cannot_run", &[("name", connection)]));
        }
        runner
    }

    pub(crate) fn list_keys(&self) {
        let events = self.events.clone();
        let directory = self.ssh_directory();
        self.tasks.spawn("keys", Scope::Background, move |_| async move {
            let keys = match directory {
                Some(directory) => scan_in(directory).await,
                None => Vec::new(),
            };
            let _ = events.send(Event::Keys(keys));
        });
    }

    pub(crate) fn generate_key(&self, kind: KeyKind, name: String, comment: String, passphrase: Passphrase) {
        if let Some(problem) = name_problem(&name) {
            self.emit(Event::KeyFailed(Message::new(name_text(problem))));
            return;
        }
        if comment.chars().count() > MAX_COMMENT_CHARS || comment.chars().any(char::is_control) {
            self.emit(Event::KeyFailed(Message::new(i18n::text("keys.bad_comment"))));
            return;
        }
        let Some(directory) = self.ssh_directory() else {
            self.emit(Event::KeyFailed(Message::new(i18n::text("keys.no_home"))));
            return;
        };
        let events = self.events.clone();
        self.tasks.spawn("generate-key", Scope::Background, move |_| async move {
            let (saving, saved_name) = (directory.clone(), name.clone());
            let made = tokio::task::spawn_blocking(move || {
                let key = porthmos_keys::generate(kind, &comment, Some(passphrase.as_str())).map_err(|err| {
                    Message::new(i18n::text_with("keys.generate_failed", &[("reason", &err.to_string())]))
                })?;
                local::save(&saving, &saved_name, &key).map_err(|err| match err {
                    local::SaveError::Name(problem) => Message::new(name_text(problem)),
                    local::SaveError::Exists(path) => {
                        Message::new(i18n::text_with("keys.exists", &[("path", &path.display().to_string())]))
                    }
                    local::SaveError::Io(err) => {
                        Message::new(i18n::text_with("keys.save_failed", &[("reason", &err.to_string())]))
                    }
                })?;
                Ok::<_, Message>(key.fingerprint.clone())
            })
            .await;
            match made {
                Ok(Ok(fingerprint)) => {
                    let _ = events.send(Event::KeyGenerated { name, fingerprint });
                    let _ = events.send(Event::Keys(scan_in(directory).await));
                }
                Ok(Err(message)) => {
                    let _ = events.send(Event::KeyFailed(message));
                }
                Err(err) => {
                    let message = i18n::text_with("keys.generate_failed", &[("reason", &err.to_string())]);
                    let _ = events.send(Event::KeyFailed(Message::new(message)));
                }
            }
        });
    }

    pub(crate) fn list_authorized_keys(&self, connection: String) {
        let Some(runner) = self.key_runner(&connection) else {
            return;
        };
        let events = self.events.clone();
        self.tasks.spawn("authorized-keys", Scope::Background, move |_| async move {
            let outcome = read_authorized(&runner).await.map(|text| authorized::entries(&text));
            let _ = events.send(Event::AuthorizedKeys { connection, outcome });
        });
    }

    pub(crate) fn install_key(&self, connection: String, public_line: String) {
        let key = match parse_public(&public_line) {
            Ok(key) => key,
            Err(_) => {
                self.report(Severity::Error, i18n::text("keys.invalid_key"));
                return;
            }
        };
        let Some(runner) = self.key_runner(&connection) else {
            return;
        };
        let (events, reporter) = (self.events.clone(), self.reporter.clone());
        let fingerprint = porthmos_keys::describe(&key).fingerprint;
        self.tasks.spawn("install-key", Scope::Background, move |_| async move {
            let result = async {
                let text = read_authorized(&runner).await?;
                let Some(next) =
                    authorized::add(&text, &public_line).map_err(|_| Message::new(i18n::text("keys.invalid_key")))?
                else {
                    return Ok((false, text));
                };
                write_authorized(&runner, &next).await?;
                Ok::<_, Message>((true, next))
            }
            .await;
            match result {
                Ok((added, text)) => {
                    let _ = events.send(Event::KeyInstalled { connection: connection.clone(), fingerprint, added });
                    let _ = events.send(Event::AuthorizedKeys { connection, outcome: Ok(authorized::entries(&text)) });
                }
                Err(message) => reporter.report(Severity::Error, message),
            }
        });
    }

    pub(crate) fn remove_authorized_key(&self, connection: String, fingerprint: String) {
        let Some(runner) = self.key_runner(&connection) else {
            return;
        };
        let (events, reporter) = (self.events.clone(), self.reporter.clone());
        self.tasks.spawn("remove-key", Scope::Background, move |_| async move {
            let result = async {
                let text = read_authorized(&runner).await?;
                let (next, removed) = authorized::remove(&text, &fingerprint);
                if removed > 0 {
                    write_authorized(&runner, &next).await?;
                }
                Ok::<_, Message>((next, removed))
            }
            .await;
            match result {
                Ok((text, removed)) => {
                    if removed > 0 {
                        let shown = i18n::plural_with("keys.removed", removed, &[("name", &connection)]);
                        reporter.report(Severity::Info, Message::new(shown));
                    }
                    let _ = events.send(Event::AuthorizedKeys { connection, outcome: Ok(authorized::entries(&text)) });
                }
                Err(message) => reporter.report(Severity::Error, message),
            }
        });
    }
}

#[cfg(test)]
mod tests;

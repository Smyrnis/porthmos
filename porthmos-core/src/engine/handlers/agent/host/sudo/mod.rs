//! Lets the owner give a sudo password for one approved command, without the agent ever seeing it.
//!
//! The password stays in this process and in the script sent to the server's shell; a `sudo` function at the
//! top of that script feeds it to `sudo -S`, so it is in no argument list. It is used once and is taken out of
//! anything the command prints.

use std::sync::{Arc, Mutex, PoisonError};

use porthmos_vfs::{CommandOutput, CommandRunner, ProtocolError, async_trait};

use crate::Passphrase;

const SHELL: &str = "sh -s";
const HIDDEN: &str = "[REDACTED]";

pub(crate) type Password = Arc<Mutex<Option<Passphrase>>>;

pub(crate) struct SudoRunner {
    inner: Arc<dyn CommandRunner>,
    password: Password,
}

impl SudoRunner {
    pub(crate) fn new(inner: Arc<dyn CommandRunner>, password: Password) -> Self {
        Self { inner, password }
    }
}

/// The script with a `sudo` that answers its own password prompt.
fn with_password(script: &[u8], password: &str) -> Vec<u8> {
    let quoted = porthmos_broker::shell_quote(password);
    let function = format!(
        "sudo() {{ if [ \"$1\" = -n ]; then shift; fi; printf '%s\\n' {quoted} | command sudo -S -p '' \"$@\"; }}\n"
    );
    let mut text = function.into_bytes();
    text.extend_from_slice(script);
    text
}

fn hide(bytes: Vec<u8>, password: &str) -> Vec<u8> {
    match String::from_utf8(bytes) {
        Ok(text) => text.replace(password, HIDDEN).into_bytes(),
        Err(error) => error.into_bytes(),
    }
}

#[async_trait]
impl CommandRunner for SudoRunner {
    async fn run_with_input(&self, command: &str, input: &[u8]) -> Result<CommandOutput, ProtocolError> {
        let uses_sudo = command == SHELL && String::from_utf8_lossy(input).contains("sudo");
        let given = uses_sudo.then(|| self.password.lock().unwrap_or_else(PoisonError::into_inner).take()).flatten();
        let Some(given) = given else {
            return self.inner.run_with_input(command, input).await;
        };
        let password = given.as_str();
        let mut output = self.inner.run_with_input(command, &with_password(input, password)).await?;
        output.stdout = hide(output.stdout, password);
        output.stderr = hide(output.stderr, password);
        Ok(output)
    }
}

#[cfg(test)]
mod tests;

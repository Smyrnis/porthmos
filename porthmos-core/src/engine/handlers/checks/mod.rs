use std::{sync::Arc, time::Duration};

use porthmos_monitor::{Check, CheckOutcome, SHELL_COMMAND, check_script, parse_check};
use porthmos_vfs::CommandRunner;
use tokio::time::timeout;

use super::{
    super::{Engine, Event, Internal, SessionId},
    first_line,
};
use crate::{i18n, tasks::Scope};

pub(crate) const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

async fn run(runner: Arc<dyn CommandRunner>, check: &Check) -> CheckOutcome {
    let ran = timeout(CHECK_TIMEOUT, runner.run_with_input(SHELL_COMMAND, check_script(check).as_bytes())).await;
    match ran {
        Err(_) => CheckOutcome::Failed(i18n::text("monitor.reason_timeout")),
        Ok(Err(error)) => CheckOutcome::Failed(error.to_string()),
        Ok(Ok(output)) => parse_check(check, &output.stdout).unwrap_or_else(|| {
            CheckOutcome::Failed(first_line(&output.stderr).unwrap_or_else(|| i18n::text("ports.reason_unreadable")))
        }),
    }
}

impl Engine {
    pub(crate) fn check_connectivity(&mut self, session: SessionId, check: Check) {
        let Some(live) = self.book.sessions.get(&session) else {
            return;
        };
        let Some(runner) = live.fs.runner() else {
            let outcome = CheckOutcome::Failed(i18n::text("ports.unavailable_no_runner"));
            self.emit(Event::Connectivity { session, check, outcome });
            return;
        };
        let Some(generation) = self.check_run.begin(session) else {
            return;
        };
        let internal = self.internal.clone();
        self.tasks.spawn("connectivity-check", Scope::Session(session), move |_| async move {
            let outcome = run(runner, &check).await;
            let _ = internal.send(Internal::Connectivity { session, generation, check, outcome });
        });
    }

    pub(crate) fn connectivity_checked(
        &mut self, session: SessionId, generation: u64, check: Check, outcome: CheckOutcome,
    ) {
        if self.check_run.finish(session, generation).is_some() {
            self.emit(Event::Connectivity { session, check, outcome });
        }
    }

    pub(crate) fn stop_checks(&mut self, session: SessionId) {
        self.check_run.stop(session);
    }
}

#[cfg(test)]
mod tests;

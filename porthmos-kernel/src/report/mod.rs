use std::fmt::Debug;

use tokio::sync::mpsc::UnboundedSender;

use crate::{Message, Severity};

/// An event type that can carry a notice for the user.
pub trait Notice {
    fn notice(severity: Severity, message: Message) -> Self;
}

/// Logs a problem and shows it to the user as a notice on the event channel.
pub struct Reporter<E> {
    events: UnboundedSender<E>,
}

impl<E> Clone for Reporter<E> {
    fn clone(&self) -> Self {
        Self { events: self.events.clone() }
    }
}

impl<E: Notice> Reporter<E> {
    pub fn new(events: UnboundedSender<E>) -> Self {
        Self { events }
    }

    #[track_caller]
    pub fn log(&self, severity: Severity, message: &str) {
        let at = std::panic::Location::caller();
        match severity {
            Severity::Error => tracing::error!(%at, "{message}"),
            Severity::Warning => tracing::warn!(%at, "{message}"),
            Severity::Info => tracing::info!(%at, "{message}"),
        }
    }

    pub fn show(&self, severity: Severity, message: impl Into<Message>) {
        let _ = self.events.send(E::notice(severity, message.into()));
    }

    #[track_caller]
    pub fn report(&self, severity: Severity, message: impl Into<Message>) {
        let message = message.into();
        self.log(severity, &message.to_string());
        self.show(severity, message);
    }

    #[track_caller]
    pub fn report_cause(&self, severity: Severity, message: impl Into<Message>, cause: &dyn Debug) {
        tracing::debug!("{cause:?}");
        self.report(severity, message);
    }
}

#[cfg(test)]
mod tests;

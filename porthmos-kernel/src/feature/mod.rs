//! The kernel half of a feature: what the engine asks of it, and what it may ask of the engine.
//!
//! It has no iced. The desktop half (view, update, subscription, rail entry, actions, modals) lives in the GUI crate.
//! Features talk to the engine and to each other only through [`Envelope`]s and the narrow [`Context`].

use std::{any::Any, collections::BTreeMap, fmt, sync::Arc};

use crate::{Message, SessionId, Severity, tasks::Tasks};

/// Names a feature. The id is also the namespace of its strings and its envelopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureId(pub &'static str);

/// A message addressed to one feature. Only the addressee knows the payload type.
///
/// The payload sits behind an `Arc` because `Command` and `Event` are `Clone` and `PartialEq`; two envelopes are
/// equal when they are the same message.
#[derive(Clone)]
pub struct Envelope {
    to: FeatureId,
    payload: Arc<dyn Any + Send + Sync>,
}

impl Envelope {
    pub fn new<T: Any + Send + Sync>(to: FeatureId, payload: T) -> Self {
        Self { to, payload: Arc::new(payload) }
    }

    pub fn to(&self) -> FeatureId {
        self.to
    }

    /// The payload as `T`, or `None` when the payload is another type.
    pub fn payload<T: Any>(&self) -> Option<&T> {
        self.payload.downcast_ref()
    }

    /// The payload as an owned `T`. The envelope comes back when the payload is another type or when
    /// someone else still holds a copy of the message.
    pub fn take<T: Any + Send + Sync>(self) -> Result<T, Envelope> {
        let to = self.to;
        match self.payload.downcast::<T>() {
            Ok(payload) => Arc::try_unwrap(payload).map_err(|payload| Envelope { to, payload }),
            Err(payload) => Err(Envelope { to, payload }),
        }
    }
}

impl fmt::Debug for Envelope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Envelope(to {})", self.to.0)
    }
}

impl PartialEq for Envelope {
    fn eq(&self, other: &Self) -> bool {
        self.to == other.to && Arc::ptr_eq(&self.payload, &other.payload)
    }
}

impl Eq for Envelope {}

/// A read-only account of a feature for the status bar, the side rail and other features' badges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// Items doing their job right now (running tunnels).
    pub active: usize,
    /// Items the feature holds in all.
    pub total: usize,
    /// `active`, split by the connection each item belongs to.
    pub active_on: BTreeMap<String, usize>,
    /// Local ports that lead to a remote port of a connection.
    pub forwards: Vec<Forward>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forward {
    pub connection: String,
    pub remote_port: u16,
    pub local_port: u16,
}

/// What a feature adds to the settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsSection {
    pub title: &'static str,
}

/// Where a feature's task results and messages to other features are delivered, from any thread.
pub type Outbox = Arc<dyn Fn(Envelope) + Send + Sync>;

/// What the engine offers a feature. The engine implements it; the feature sees it only as a [`Context`].
pub trait Services {
    /// Logs a problem and shows it to the user.
    fn report(&self, severity: Severity, message: Message);
    /// Shows a plain notice to the user, without logging it.
    fn info(&self, message: Message);
    /// Sends an event to the desktop half of the feature.
    fn emit(&self, event: Envelope);
    fn outbox(&self) -> Outbox;
    fn tasks(&self) -> &Tasks;
    /// The newest live session of the named connection.
    fn session_for(&self, connection: &str) -> Option<SessionId>;
    /// Something a live session offers, found by its type (see [`Context::capability`]).
    fn capability(&self, session: SessionId, wanted: std::any::TypeId) -> Option<Box<dyn Any + Send>>;
}

pub struct Context<'a> {
    services: &'a dyn Services,
}

impl<'a> Context<'a> {
    pub fn new(services: &'a dyn Services) -> Self {
        Self { services }
    }

    #[track_caller]
    pub fn report(&self, severity: Severity, message: impl Into<Message>) {
        self.services.report(severity, message.into());
    }

    pub fn info(&self, message: impl Into<Message>) {
        self.services.info(message.into());
    }

    /// Sends an event to the desktop half of this feature.
    pub fn emit<T: Any + Send + Sync>(&self, feature: FeatureId, event: T) {
        self.services.emit(Envelope::new(feature, event));
    }

    /// Queues a message for a feature (this one, or another); it arrives in its `handle_command`.
    pub fn send(&self, message: Envelope) {
        (self.services.outbox())(message);
    }

    /// A handle that delivers messages from a spawned task.
    pub fn outbox(&self) -> Outbox {
        self.services.outbox()
    }

    pub fn tasks(&self) -> &Tasks {
        self.services.tasks()
    }

    pub fn session_for(&self, connection: &str) -> Option<SessionId> {
        self.services.session_for(connection)
    }

    /// What the live session offers as type `T` (for example its port forwarder), or `None`.
    pub fn capability<T: Any + Send>(&self, session: SessionId) -> Option<T> {
        let found = self.services.capability(session, std::any::TypeId::of::<T>())?;
        found.downcast::<T>().ok().map(|boxed| *boxed)
    }
}

/// The part of a feature that runs in the engine.
pub trait Feature: Send {
    fn id(&self) -> FeatureId;

    /// Runs once, when the engine starts: publish the feature's first state.
    fn started(&mut self, _context: &Context<'_>) {}

    /// A command or a task result addressed to this feature.
    fn handle_command(&mut self, context: &Context<'_>, command: Envelope);

    fn summary(&self) -> Summary {
        Summary::default()
    }

    fn settings_section(&self) -> Option<SettingsSection> {
        None
    }

    /// A session is open: first connect, or the link came back.
    fn session_connected(&mut self, _context: &Context<'_>, _session: SessionId, _connection: &str) {}

    /// The user closed the session.
    fn session_closed(&mut self, _context: &Context<'_>, _session: SessionId) {}

    /// The link to the server dropped.
    fn session_lost(&mut self, _context: &Context<'_>, _session: SessionId) {}

    fn connection_renamed(&mut self, _context: &Context<'_>, _old: &str, _new: &str) {}

    fn connection_deleted(&mut self, _context: &Context<'_>, _connection: &str) {}
}

/// The features the engine runs, in registration order.
#[derive(Default)]
pub struct Features {
    list: Vec<Box<dyn Feature>>,
}

impl Features {
    pub fn new(list: Vec<Box<dyn Feature>>) -> Self {
        Self { list }
    }

    /// Hands the envelope to the feature it names. An unknown id is dropped and returned as `false`.
    pub fn route(&mut self, context: &Context<'_>, envelope: Envelope) -> bool {
        match self.list.iter_mut().find(|feature| feature.id() == envelope.to()) {
            Some(feature) => {
                feature.handle_command(context, envelope);
                true
            }
            None => false,
        }
    }

    pub fn each(&mut self, mut call: impl FnMut(&mut dyn Feature)) {
        for feature in &mut self.list {
            call(feature.as_mut());
        }
    }

    pub fn summary(&self, id: FeatureId) -> Option<Summary> {
        self.list.iter().find(|feature| feature.id() == id).map(|feature| feature.summary())
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

#[cfg(test)]
mod tests;

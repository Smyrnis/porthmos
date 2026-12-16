//! A stand-in for the engine: what a feature sees through `Services`, with the sessions and the queues in plain
//! sight so tests can drive the feature the way the engine does.

use std::{
    any::{Any, TypeId},
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicU64},
};

use porthmos_core::{Message, Severity};
use porthmos_kernel::{
    Context, Envelope, Feature, Outbox, Services, SessionId,
    tasks::{Scope, Tasks},
};
use porthmos_tunnel::TunnelSpec;
use porthmos_vfs::{FileSystem, PortForwarder, testing::FakeFs};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{TunnelCommand, TunnelEvent, TunnelStatus, TunnelsFeature};

type Session = (String, Arc<dyn FileSystem>);

struct Engine {
    tasks: Tasks,
    events: UnboundedSender<Envelope>,
    internal: UnboundedSender<Envelope>,
    notices: Mutex<Vec<(Severity, String)>>,
    sessions: Mutex<HashMap<SessionId, Session>>,
    next_session: AtomicU64,
}

impl Services for Engine {
    fn report(&self, severity: Severity, message: Message) {
        self.notices.lock().unwrap().push((severity, message.to_string()));
    }

    fn info(&self, message: Message) {
        self.notices.lock().unwrap().push((Severity::Info, message.to_string()));
    }

    fn emit(&self, event: Envelope) {
        let _ = self.events.send(event);
    }

    fn outbox(&self) -> Outbox {
        let internal = self.internal.clone();
        Arc::new(move |envelope| {
            let _ = internal.send(envelope);
        })
    }

    fn tasks(&self) -> &Tasks {
        &self.tasks
    }

    fn session_for(&self, connection: &str) -> Option<SessionId> {
        let sessions = self.sessions.lock().unwrap();
        sessions.iter().filter(|(_, (name, _))| name == connection).map(|(&id, _)| id).max()
    }

    fn capability(&self, session: SessionId, wanted: TypeId) -> Option<Box<dyn Any + Send>> {
        let sessions = self.sessions.lock().unwrap();
        let (_, fs) = sessions.get(&session)?;
        if wanted == TypeId::of::<Arc<dyn PortForwarder>>() {
            return fs.forwarder().map(|forwarder| Box::new(forwarder) as Box<dyn Any + Send>);
        }
        None
    }
}

pub(crate) struct TestTunnels {
    pub(crate) feature: TunnelsFeature,
    engine: Engine,
    events: UnboundedReceiver<Envelope>,
    pub(crate) internal: UnboundedReceiver<Envelope>,
    pub(crate) dir: tempfile::TempDir,
}

pub(crate) fn test_tunnels() -> TestTunnels {
    let dir = tempfile::tempdir().unwrap();
    let (events_tx, events) = unbounded_channel();
    let (internal_tx, internal) = unbounded_channel();
    let engine = Engine {
        tasks: Tasks::new(|name, scope: Scope, message| panic!("task {name} of {scope:?} panicked: {message}")),
        events: events_tx,
        internal: internal_tx,
        notices: Mutex::new(Vec::new()),
        sessions: Mutex::new(HashMap::new()),
        next_session: AtomicU64::new(1),
    };
    let file = dir.path().join("tunnels.toml");
    TestTunnels { feature: TunnelsFeature::new(crate::Tunnels::default(), file), engine, events, internal, dir }
}

impl TestTunnels {
    fn context(&self) -> Context<'_> {
        Context::new(&self.engine)
    }

    pub(crate) fn handle(&mut self, command: TunnelCommand) {
        let context = Context::new(&self.engine);
        self.feature.handle_command(&context, Envelope::new(crate::ID, command));
    }

    /// Handles a message the feature sent itself (a task result), as the engine does.
    pub(crate) fn handle_internal(&mut self, envelope: Envelope) {
        let context = Context::new(&self.engine);
        self.feature.handle_command(&context, envelope);
    }

    pub(crate) fn status_of(&self, spec: &TunnelSpec) -> TunnelStatus {
        self.feature.tunnel_status(&self.context(), spec)
    }

    pub(crate) fn publish(&self) {
        self.feature.publish_tunnels(&self.context());
    }

    pub(crate) fn add_session(&mut self, name: &str) -> (SessionId, FakeFs) {
        let fs = FakeFs::new();
        let id = self.add_session_with(name, Arc::new(fs.clone()));
        (id, fs)
    }

    pub(crate) fn add_session_with(&mut self, name: &str, fs: Arc<dyn FileSystem>) -> SessionId {
        let id = self.engine.next_session.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.engine.sessions.lock().unwrap().insert(id, (name.to_string(), fs));
        id
    }

    /// A session opens: the engine adds it, then tells the features.
    pub(crate) fn connect(&mut self, name: &str, fs: Arc<dyn FileSystem>) -> SessionId {
        let id = self.add_session_with(name, fs);
        let context = Context::new(&self.engine);
        self.feature.session_connected(&context, id, name);
        id
    }

    pub(crate) fn disconnect(&mut self, session: SessionId) {
        self.engine.sessions.lock().unwrap().remove(&session);
        let context = Context::new(&self.engine);
        self.feature.session_closed(&context, session);
    }

    /// The link of a session drops: the session stays, the features are told.
    pub(crate) fn lose(&mut self, session: SessionId) {
        let context = Context::new(&self.engine);
        self.feature.session_lost(&context, session);
    }

    /// The link of a session is back.
    pub(crate) fn recover(&mut self, session: SessionId) {
        let name = self.engine.sessions.lock().unwrap().get(&session).map(|(name, _)| name.clone()).unwrap();
        let context = Context::new(&self.engine);
        self.feature.session_connected(&context, session, &name);
    }

    pub(crate) fn renamed(&mut self, old: &str, new: &str) {
        for (name, _) in self.engine.sessions.lock().unwrap().values_mut() {
            if name == old {
                *name = new.to_string();
            }
        }
        let context = Context::new(&self.engine);
        self.feature.connection_renamed(&context, old, new);
    }

    pub(crate) fn deleted(&mut self, connection: &str) {
        let context = Context::new(&self.engine);
        self.feature.connection_deleted(&context, connection);
    }

    /// The events sent to the desktop since the last call; notices are dropped with them.
    pub(crate) fn drain(&mut self) -> Vec<TunnelEvent> {
        self.engine.notices.lock().unwrap().clear();
        std::iter::from_fn(|| self.events.try_recv().ok())
            .filter_map(|envelope| envelope.payload::<TunnelEvent>().cloned())
            .collect()
    }

    pub(crate) fn notices(&mut self) -> Vec<(Severity, String)> {
        std::mem::take(&mut *self.engine.notices.lock().unwrap())
    }
}

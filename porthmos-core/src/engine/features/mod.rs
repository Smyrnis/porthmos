//! Where the engine meets the features plugged into it: routing, the session broadcast and what they may use.

use std::{
    any::{Any, TypeId},
    sync::Arc,
};

use porthmos_kernel::{Context, Envelope, Feature, Features, Outbox, Services};
use porthmos_vfs::PortForwarder;

use super::{Engine, Event, Internal, SessionId};
use crate::{Message, Severity, tasks::Tasks};

impl Services for Engine {
    #[track_caller]
    fn report(&self, severity: Severity, message: Message) {
        self.reporter.report(severity, message);
    }

    fn info(&self, message: Message) {
        Engine::info(self, message);
    }

    fn emit(&self, event: Envelope) {
        Engine::emit(self, Event::Feature(event));
    }

    fn outbox(&self) -> Outbox {
        let internal = self.internal.clone();
        Arc::new(move |envelope| {
            let _ = internal.send(Internal::Feature(envelope));
        })
    }

    fn tasks(&self) -> &Tasks {
        &self.tasks
    }

    fn session_for(&self, connection: &str) -> Option<SessionId> {
        Engine::session_for(self, connection)
    }

    fn capability(&self, session: SessionId, wanted: TypeId) -> Option<Box<dyn Any + Send>> {
        let live = self.book.sessions.get(&session)?;
        if wanted == TypeId::of::<Arc<dyn PortForwarder>>() {
            return live.fs.forwarder().map(|forwarder| Box::new(forwarder) as Box<dyn Any + Send>);
        }
        None
    }
}

impl Engine {
    pub(crate) fn session_for(&self, connection: &str) -> Option<SessionId> {
        self.book.sessions.iter().rev().find(|(_, live)| live.name == connection).map(|(&id, _)| id)
    }

    /// Lends the feature list out for one call, because a feature gets the engine as its context.
    fn with_features<R>(&mut self, call: impl FnOnce(&mut Features, &Context<'_>) -> R) -> R {
        let mut features = std::mem::take(&mut self.features);
        let result = call(&mut features, &Context::new(&*self));
        self.features = features;
        result
    }

    pub(crate) fn route_to_feature(&mut self, envelope: Envelope) {
        let feature = envelope.to();
        if !self.with_features(|features, context| features.route(context, envelope)) {
            tracing::warn!(feature = feature.0, "a message names a feature that is not plugged in");
        }
    }

    pub(crate) fn start_features(&mut self) {
        self.broadcast(|feature, context| feature.started(context));
    }

    pub(crate) fn session_connected(&mut self, session: SessionId, connection: &str) {
        self.broadcast(|feature, context| feature.session_connected(context, session, connection));
    }

    pub(crate) fn session_closed(&mut self, session: SessionId) {
        self.broadcast(|feature, context| feature.session_closed(context, session));
    }

    pub(crate) fn session_lost(&mut self, session: SessionId) {
        self.broadcast(|feature, context| feature.session_lost(context, session));
    }

    pub(crate) fn connection_renamed(&mut self, old: &str, new: &str) {
        self.broadcast(|feature, context| feature.connection_renamed(context, old, new));
    }

    pub(crate) fn connection_deleted(&mut self, connection: &str) {
        self.broadcast(|feature, context| feature.connection_deleted(context, connection));
    }

    fn broadcast(&mut self, mut call: impl FnMut(&mut dyn Feature, &Context<'_>)) {
        self.with_features(|features, context| features.each(|feature| call(feature, context)));
    }
}

#[cfg(test)]
mod tests;

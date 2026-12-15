use std::{
    any::{Any, TypeId},
    sync::{Arc, Mutex},
};

use super::*;

const COUNTER: FeatureId = FeatureId("counter");
const OTHER: FeatureId = FeatureId("other");

#[derive(Default)]
struct Fake {
    reported: Mutex<Vec<String>>,
    emitted: Mutex<Vec<Envelope>>,
    sent: Arc<Mutex<Vec<Envelope>>>,
    tasks: Option<Tasks>,
}

impl Services for Fake {
    fn report(&self, _severity: Severity, message: Message) {
        self.reported.lock().unwrap().push(message.to_string());
    }
    fn info(&self, message: Message) {
        self.reported.lock().unwrap().push(format!("info: {message}"));
    }
    fn emit(&self, event: Envelope) {
        self.emitted.lock().unwrap().push(event);
    }
    fn outbox(&self) -> Outbox {
        let sent = self.sent.clone();
        Arc::new(move |envelope| sent.lock().unwrap().push(envelope))
    }
    fn tasks(&self) -> &Tasks {
        self.tasks.as_ref().unwrap()
    }
    fn session_for(&self, connection: &str) -> Option<SessionId> {
        (connection == "web").then_some(7)
    }
    fn capability(&self, session: SessionId, wanted: TypeId) -> Option<Box<dyn Any + Send>> {
        (session == 7 && wanted == TypeId::of::<u32>()).then(|| Box::new(99u32) as Box<dyn Any + Send>)
    }
}

#[derive(Default)]
struct Counter {
    commands: u32,
    lifecycle: Vec<String>,
}

impl Feature for Counter {
    fn id(&self) -> FeatureId {
        COUNTER
    }

    fn handle_command(&mut self, context: &Context<'_>, command: Envelope) {
        if let Some(amount) = command.payload::<u32>() {
            self.commands += amount;
            context.emit(COUNTER, self.commands);
        }
    }

    fn summary(&self) -> Summary {
        Summary { active: self.commands as usize, ..Summary::default() }
    }

    fn session_connected(&mut self, _context: &Context<'_>, session: SessionId, connection: &str) {
        self.lifecycle.push(format!("connected {session} {connection}"));
    }

    fn session_closed(&mut self, _context: &Context<'_>, session: SessionId) {
        self.lifecycle.push(format!("closed {session}"));
    }

    fn session_lost(&mut self, _context: &Context<'_>, session: SessionId) {
        self.lifecycle.push(format!("lost {session}"));
    }
}

#[test]
fn the_envelope_hands_its_payload_only_to_the_matching_type() {
    let envelope = Envelope::new(COUNTER, 5u32);
    assert_eq!(envelope.to(), COUNTER);
    assert_eq!(envelope.payload::<u32>(), Some(&5));
    assert_eq!(envelope.payload::<String>(), None);
}

#[test]
fn an_owned_payload_is_taken_only_by_its_type_and_only_when_unshared() {
    assert_eq!(Envelope::new(COUNTER, 5u32).take::<u32>().ok(), Some(5));
    let wrong = Envelope::new(COUNTER, 5u32).take::<String>().unwrap_err();
    assert_eq!(wrong.payload::<u32>(), Some(&5));
    let shared = Envelope::new(COUNTER, 5u32);
    let copy = shared.clone();
    assert!(shared.take::<u32>().is_err());
    assert_eq!(copy.take::<u32>().ok(), Some(5));
}

#[test]
fn an_envelope_equals_only_itself() {
    let envelope = Envelope::new(COUNTER, 5u32);
    assert_eq!(envelope, envelope.clone());
    assert_ne!(envelope, Envelope::new(COUNTER, 5u32));
}

#[test]
fn route_delivers_to_the_named_feature_and_drops_unknown_ids() {
    let fake = Fake::default();
    let context = Context::new(&fake);
    let mut features = Features::new(vec![Box::new(Counter::default())]);
    assert!(features.route(&context, Envelope::new(COUNTER, 3u32)));
    assert!(features.route(&context, Envelope::new(COUNTER, 4u32)));
    assert!(!features.route(&context, Envelope::new(OTHER, 1u32)));
    assert_eq!(features.summary(COUNTER).unwrap().active, 7);
    assert_eq!(features.summary(OTHER), None);
    assert_eq!(fake.emitted.lock().unwrap().last().unwrap().payload::<u32>(), Some(&7));
}

#[test]
fn each_reaches_every_feature_for_the_session_broadcast() {
    let fake = Fake::default();
    let context = Context::new(&fake);
    let mut features = Features::new(vec![Box::new(Counter::default()), Box::new(Counter::default())]);
    features.each(|feature| feature.session_connected(&context, 1, "web"));
    features.each(|feature| feature.session_lost(&context, 1));
    features.each(|feature| feature.session_closed(&context, 1));
    let mut seen = Vec::new();
    features.each(|feature| seen.push(feature.summary().active));
    assert_eq!(seen, vec![0, 0]);
}

#[test]
fn context_reads_sessions_and_sends_through_the_outbox() {
    let fake = Fake::default();
    let context = Context::new(&fake);
    assert_eq!(context.session_for("web"), Some(7));
    assert_eq!(context.session_for("db"), None);
    assert_eq!(context.capability::<u32>(7), Some(99));
    assert_eq!(context.capability::<u32>(8), None);
    assert_eq!(context.capability::<String>(7), None);
    context.send(Envelope::new(OTHER, 1u32));
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
}

#[test]
fn context_reports_through_the_engine() {
    let fake = Fake::default();
    let context = Context::new(&fake);
    context.report(Severity::Error, "broken");
    context.info("fine");
    assert_eq!(*fake.reported.lock().unwrap(), vec!["broken".to_string(), "info: fine".to_string()]);
}

use std::sync::{Arc, Mutex};

use porthmos_kernel::{Context, Envelope, Feature, FeatureId, Features, Summary};

use crate::{
    Severity,
    engine::{
        Command, Event, Internal,
        testing::{TestEngine, sample_entry, test_engine},
    },
};

const RECORDER: FeatureId = FeatureId("recorder");

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    fn push(&self, line: impl Into<String>) {
        self.0.lock().unwrap().push(line.into());
    }
}

struct Recorder(Log);

impl Feature for Recorder {
    fn id(&self) -> FeatureId {
        RECORDER
    }

    fn started(&mut self, _context: &Context<'_>) {
        self.0.push("started");
    }

    fn handle_command(&mut self, context: &Context<'_>, command: &Envelope) {
        let Some(text) = command.payload::<String>() else {
            return;
        };
        self.0.push(format!("command {text}"));
        match text.as_str() {
            "emit" => context.emit(RECORDER, "event".to_string()),
            "report" => context.report(Severity::Warning, "reported"),
            "again" => context.send(Envelope::new(RECORDER, "second".to_string())),
            _ => {}
        }
    }

    fn summary(&self) -> Summary {
        Summary { total: self.0.lines().len(), ..Summary::default() }
    }

    fn session_connected(&mut self, _context: &Context<'_>, session: u64, connection: &str) {
        self.0.push(format!("connected {session} {connection}"));
    }

    fn session_closed(&mut self, _context: &Context<'_>, session: u64) {
        self.0.push(format!("closed {session}"));
    }

    fn session_lost(&mut self, _context: &Context<'_>, session: u64) {
        self.0.push(format!("lost {session}"));
    }

    fn connection_renamed(&mut self, _context: &Context<'_>, old: &str, new: &str) {
        self.0.push(format!("renamed {old} {new}"));
    }

    fn connection_deleted(&mut self, _context: &Context<'_>, connection: &str) {
        self.0.push(format!("deleted {connection}"));
    }
}

fn engine_with_recorder() -> (TestEngine, Log) {
    let log = Log::default();
    let mut t = test_engine();
    t.engine.features = Features::new(vec![Box::new(Recorder(log.clone()))]);
    (t, log)
}

fn say(text: &str) -> Envelope {
    Envelope::new(RECORDER, text.to_string())
}

#[tokio::test]
async fn a_command_envelope_reaches_the_feature_it_names() {
    let (mut t, log) = engine_with_recorder();
    t.engine.handle_command(Command::Feature(say("hello")));
    t.engine.handle_command(Command::Feature(Envelope::new(FeatureId("unknown"), 1u8)));
    assert_eq!(log.lines(), vec!["command hello"]);
}

#[tokio::test]
async fn a_feature_event_reaches_the_event_channel() {
    let (mut t, _log) = engine_with_recorder();
    t.engine.handle_command(Command::Feature(say("emit")));
    let emitted: Vec<String> = t
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            Event::Feature(envelope) => envelope.payload::<String>().cloned(),
            _ => None,
        })
        .collect();
    assert_eq!(emitted, vec!["event"]);
}

#[tokio::test]
async fn a_feature_can_report_to_the_user() {
    let (mut t, _log) = engine_with_recorder();
    t.engine.handle_command(Command::Feature(say("report")));
    assert_eq!(t.first_notice(), Some((Severity::Warning, "reported".to_string())));
}

#[tokio::test]
async fn a_message_sent_by_a_feature_arrives_through_the_internal_queue() {
    let (mut t, log) = engine_with_recorder();
    t.engine.handle_command(Command::Feature(say("again")));
    let queued = t.internal.recv().await.unwrap();
    assert!(matches!(queued, Internal::Feature(_)));
    t.engine.handle_internal(queued);
    assert_eq!(log.lines(), vec!["command again", "command second"]);
}

#[tokio::test]
async fn features_start_once_when_the_engine_starts() {
    let (mut t, log) = engine_with_recorder();
    t.engine.start_features();
    assert_eq!(log.lines(), vec!["started"]);
}

#[tokio::test]
async fn the_session_lifecycle_is_broadcast_to_every_feature() {
    let (mut t, log) = engine_with_recorder();
    let fs: Arc<dyn porthmos_vfs::FileSystem> = Arc::new(porthmos_vfs::testing::FakeFs::new());
    let protocol: Arc<dyn porthmos_vfs::Protocol> =
        Arc::new(porthmos_vfs::testing::FakeProtocol::new(porthmos_vfs::testing::FakeFs::new()));
    t.engine.finish_connect(sample_entry("web"), protocol, fs, None);
    let session = *t.engine.book.sessions.keys().next().unwrap();

    t.engine.session_health_changed(session, false);
    t.engine.session_health_changed(session, true);
    t.engine.disconnect(session);

    let order: Vec<String> = log
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("lost") || line.starts_with("closed") || line.starts_with("connected"))
        .collect();
    assert_eq!(
        order,
        vec![
            format!("connected {session} web"),
            format!("lost {session}"),
            format!("connected {session} web"),
            format!("closed {session}"),
        ]
    );
}

#[tokio::test]
async fn renaming_and_deleting_a_connection_is_broadcast() {
    let (mut t, log) = engine_with_recorder();
    t.engine.connection_renamed("old", "new");
    t.engine.connection_deleted("new");
    assert_eq!(log.lines(), vec!["renamed old new", "deleted new"]);
}

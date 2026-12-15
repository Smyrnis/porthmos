use std::sync::{Arc, Mutex};

use porthmos_vfs::{Environment, FileSystem, testing::FakeFs};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::{Engine, EngineParts, Event, Internal, LiveSession, SessionId};
use crate::{
    Paths, Severity,
    config::{bookmarks::Bookmarks, settings::TransferSettings},
    profiles::{ConnectionEntry, ConnectionSource},
    secrets::{SecretBackend, Secrets, TestBackend},
};

pub(crate) struct TestEngine {
    pub(crate) engine: Engine,
    pub(crate) events: UnboundedReceiver<Event>,
    pub(crate) internal: UnboundedReceiver<Internal>,
    pub(crate) dir: tempfile::TempDir,
}

pub(crate) fn test_engine() -> TestEngine {
    engine_with(Secrets::new(None))
}

pub(crate) fn test_engine_with_secrets(backend: Arc<TestBackend>) -> TestEngine {
    let backend: Arc<dyn SecretBackend> = backend;
    engine_with(
        Secrets::new(Some(backend))
            .with_timing(std::time::Duration::from_secs(10), std::time::Duration::from_millis(20)),
    )
}

fn engine_with(secrets: Secrets) -> TestEngine {
    let dir = tempfile::tempdir().unwrap();
    let (events_tx, events) = unbounded_channel();
    let (internal_tx, internal) = unbounded_channel();
    let paths = Paths::in_dir(dir.path());
    let history = crate::history::History::load(&paths).0;
    let last_used = crate::last_used::LastUsed::load(&paths).0;
    let update_record = crate::update::record::UpdateRecord::load(&paths, "gui").0;
    let parts = EngineParts {
        paths,
        env: Environment::default(),
        protocols: Vec::new(),
        local_fs: Arc::new(porthmos_lfs::LocalFs::new(dir.path().to_path_buf())),
        transfers: TransferSettings::default(),
        bookmarks: Bookmarks::default(),
        tunnels: crate::config::tunnels::Tunnels::default(),
        snippets: crate::config::snippets::Snippets::default(),
        secrets,
        redaction: crate::config::RedactionSettings::default(),
        agent: crate::config::AgentSettings::default(),
        providers: crate::config::ProviderSettings::default(),
        history,
        last_used,
        edit: crate::config::settings::EditSettings::default(),
        search: crate::config::SearchSettings::default(),
        update: crate::config::UpdateSettings { mode: crate::config::UpdateMode::Off, ..Default::default() },
        reopen: crate::config::ReopenMode::Off,
        reconnect: false,
        update_record,
        updater: None,
        update_timing: crate::update::UpdateTiming::for_settings(&crate::config::UpdateSettings::default()),
        executable: None,
        #[cfg(feature = "update")]
        identity: crate::update::AppIdentity::new(crate::update::Product::Gui, env!("CARGO_PKG_VERSION")),
        publish_interval: std::time::Duration::ZERO,
        persist_interval: std::time::Duration::ZERO,
    };
    TestEngine { engine: Engine::new(parts, events_tx, internal_tx), events, internal, dir }
}

pub(crate) fn sample_entry(name: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        color: None,
        policy: None,
        name: name.to_string(),
        protocol: "fake".to_string(),
        host: format!("{name}.example.com"),
        port: 22,
        username: "user".to_string(),
        password: None,
        options: Default::default(),
        source: ConnectionSource::Profile,
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
    }
}

impl TestEngine {
    pub(crate) fn add_session(&mut self, name: &str) -> (SessionId, FakeFs) {
        let fs = FakeFs::new();
        let id = self.add_session_with(name, Arc::new(fs.clone()));
        (id, fs)
    }

    pub(crate) fn add_session_with(&mut self, name: &str, fs: Arc<dyn FileSystem>) -> SessionId {
        let id = self.engine.book.allocate_id();
        self.engine.book.sessions.insert(
            id,
            LiveSession {
                name: name.to_string(),
                entry: sample_entry(name),
                protocol: Arc::new(porthmos_vfs::testing::FakeProtocol::new(FakeFs::new())),
                fs,
            },
        );
        id
    }

    pub(crate) fn drain(&mut self) -> Vec<Event> {
        std::iter::from_fn(|| self.events.try_recv().ok()).collect()
    }

    pub(crate) fn connection_states(events: &[Event]) -> Vec<(String, crate::ConnectionState)> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::ConnectionState { name, state } => Some((name.clone(), *state)),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn notices(&mut self) -> Vec<(Severity, String)> {
        self.drain()
            .into_iter()
            .filter_map(|event| match event {
                Event::Notice { severity, message } => Some((severity, message.to_string())),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn first_notice(&mut self) -> Option<(Severity, String)> {
        self.notices().into_iter().next()
    }

    pub(crate) async fn next_event(&mut self) -> Event {
        tokio::time::timeout(std::time::Duration::from_secs(2), self.events.recv())
            .await
            .expect("an event within two seconds")
            .expect("the event channel is open")
    }

    pub(crate) async fn settle(&mut self) {
        const QUIET: std::time::Duration = std::time::Duration::from_millis(300);
        const LIMIT: std::time::Duration = std::time::Duration::from_secs(10);
        let started = std::time::Instant::now();
        loop {
            match tokio::time::timeout(QUIET, self.internal.recv()).await {
                Ok(Some(done)) => self.engine.handle_internal(done),
                Err(_)
                    if (!self.engine.keyring.latest.is_empty() || self.transfers_in_flight())
                        && started.elapsed() < LIMIT => {}
                Ok(None) | Err(_) => break,
            }
        }
    }

    fn transfers_in_flight(&self) -> bool {
        use crate::transfer::rows::RowState;
        self.engine
            .transfers
            .rows()
            .iter()
            .any(|row| matches!(row.state, RowState::Scanning | RowState::Running | RowState::Queued))
    }

    pub(crate) fn assert_secret_nowhere(&self, secret: &str, events: &[Event]) {
        let mut folders = vec![self.dir.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for item in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = item.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let found = bytes.windows(secret.len()).any(|window| window == secret.as_bytes());
                    assert!(!found, "{} holds the secret", path.display());
                }
            }
        }
        let printed = format!("{events:?}");
        assert!(!printed.contains(secret), "an event shows the secret: {printed}");
    }

    pub(crate) async fn run_internal(&mut self) {
        let done = tokio::time::timeout(std::time::Duration::from_secs(2), self.internal.recv())
            .await
            .expect("an internal event within two seconds")
            .expect("the internal channel is open");
        self.engine.handle_internal(done);
    }
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'a self) -> LogBuffer {
        self.clone()
    }
}

pub(crate) fn capture_logs(run: impl FnOnce()) -> String {
    // While only one dispatcher exists, tracing decides a new callsite's interest from the registering
    // thread's own dispatcher. A thread without a scoped one then caches "never" for every thread. A
    // second, permanent dispatcher makes each registration consult all of them.
    static ALWAYS_REGISTERED: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
    ALWAYS_REGISTERED.get_or_init(|| {
        tracing::Dispatch::new(
            tracing_subscriber::fmt().with_writer(std::io::sink).with_max_level(tracing::Level::TRACE).finish(),
        )
    });
    let buffer = LogBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = buffer.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap().replace('\\', "/")
}

#[cfg(feature = "update")]
pub(crate) use fake_updater::FakeUpdater;

#[cfg(feature = "update")]
mod fake_updater {
    use std::{
        collections::VecDeque,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use porthmos_update::{CheckError, Outcome, StageError, Staged, UpdateInfo, Version};
    use porthmos_vfs::async_trait;

    use crate::update::Updater;

    #[derive(Default)]
    pub(crate) struct FakeUpdater {
        pub(crate) checks: Mutex<VecDeque<Result<Outcome, CheckError>>>,
        pub(crate) stages: Mutex<VecDeque<Result<Staged, StageError>>>,
        pub(crate) progress: Mutex<Vec<(u64, u64)>>,
        pub(crate) calls: Mutex<Vec<String>>,
        pub(crate) gate: Option<Arc<tokio::sync::Notify>>,
        pub(crate) stage_waits_for_cancel: bool,
        pub(crate) saw_cancel: Arc<AtomicBool>,
        pub(crate) panic_next_check: AtomicBool,
        pub(crate) panic_next_stage: AtomicBool,
    }

    #[async_trait]
    impl Updater for FakeUpdater {
        async fn check(&self, current: &Version) -> Result<Outcome, CheckError> {
            self.calls.lock().unwrap().push(format!("check {current}"));
            if self.panic_next_check.swap(false, Ordering::Relaxed) {
                panic!("scripted panic in check");
            }
            if let Some(gate) = &self.gate {
                gate.notified().await;
            }
            self.checks.lock().unwrap().pop_front().unwrap_or(Ok(Outcome::UpToDate))
        }

        async fn stage(
            &self, update: &UpdateInfo, cancel: &AtomicBool, progress: &mut (dyn FnMut(u64, u64) + Send),
        ) -> Result<Staged, StageError> {
            self.calls.lock().unwrap().push(format!("stage {}", update.version));
            if self.panic_next_stage.swap(false, Ordering::Relaxed) {
                panic!("scripted panic in stage");
            }
            let replay = self.progress.lock().unwrap().clone();
            for (done, total) in replay {
                progress(done, total);
            }
            if self.stage_waits_for_cancel {
                while !cancel.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                self.saw_cancel.store(true, Ordering::Relaxed);
                return Err(StageError::Cancelled);
            }
            self.stages.lock().unwrap().pop_front().unwrap_or(Err(StageError::Download("no answer queued".to_string())))
        }
    }
}

pub(crate) fn utc(
    year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32,
) -> chrono::DateTime<chrono::Utc> {
    chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, year, month, day, hour, minute, second).unwrap()
}

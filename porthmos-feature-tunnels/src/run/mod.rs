use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use porthmos_broker::{TunnelDesk, TunnelDeskAction, TunnelRequest, TunnelWay};
use porthmos_core::{Message, Severity, i18n};
use porthmos_kernel::{
    Context, Envelope, Feature, SessionId, Summary,
    tasks::{Scope, wait_unless_cancelled},
};
use porthmos_tunnel::{Endpoint, Kind, Listen, RunningTunnel, StartError, StatsSnapshot, TunnelKey, TunnelSpec};
use porthmos_vfs::PortForwarder;
use tokio::sync::oneshot;

use crate::{
    ID, TunnelCommand, TunnelEvent, TunnelInfo, TunnelStatus,
    config::{self, Tunnels, TunnelsError, spec_error_text},
};

const STATS_INTERVAL: Duration = Duration::from_secs(1);

enum Live {
    Starting { session: SessionId, start: u64, cancel: Arc<AtomicBool> },
    Running { session: SessionId, tunnel: RunningTunnel },
}

impl Live {
    fn session(&self) -> SessionId {
        match self {
            Live::Starting { session, .. } | Live::Running { session, .. } => *session,
        }
    }
}

#[derive(Default)]
pub(crate) struct TunnelRun {
    live: HashMap<TunnelKey, Live>,
    pending: HashMap<TunnelKey, oneshot::Receiver<()>>,
    outcome: HashMap<TunnelKey, TunnelStatus>,
    last_stats: HashMap<TunnelKey, StatsSnapshot>,
    next_start: u64,
    ticker: Option<Arc<AtomicBool>>,
}

/// The engine half of the tunnels feature: the saved tunnels, the running ones and what to do about them.
pub struct TunnelsFeature {
    pub(crate) tunnels: Tunnels,
    file: PathBuf,
    run: TunnelRun,
}

impl TunnelsFeature {
    pub fn new(tunnels: Tunnels, file: PathBuf) -> Self {
        Self { tunnels, file, run: TunnelRun::default() }
    }

    /// Loads the saved tunnels from the tunnels file of the given paths.
    pub fn load(paths: &porthmos_core::Paths) -> anyhow::Result<(Self, Vec<porthmos_core::config::StartupWarning>)> {
        let (tunnels, warnings) = config::load(paths)?;
        Ok((Self::new(tunnels, paths.tunnels_file()), warnings))
    }

    pub(crate) fn tunnel_status(&self, context: &Context<'_>, spec: &TunnelSpec) -> TunnelStatus {
        let key = spec.key();
        match self.run.live.get(&key) {
            Some(Live::Starting { .. }) => TunnelStatus::Starting,
            Some(Live::Running { tunnel, .. }) => TunnelStatus::Running { local: tunnel.local_addr() },
            None => match self.run.outcome.get(&key) {
                Some(outcome) => outcome.clone(),
                None if context.session_for(&spec.connection).is_some() => TunnelStatus::Stopped,
                None => TunnelStatus::Offline,
            },
        }
    }

    fn tunnel_info(&self, context: &Context<'_>, spec: &TunnelSpec) -> TunnelInfo {
        let key = spec.key();
        let stats = match self.run.live.get(&key) {
            Some(Live::Running { tunnel, .. }) => tunnel.stats(),
            _ => self.run.last_stats.get(&key).copied().unwrap_or_default(),
        };
        TunnelInfo { spec: spec.clone(), status: self.tunnel_status(context, spec), stats }
    }

    pub(crate) fn publish_tunnels(&self, context: &Context<'_>) {
        let rows = self.tunnels.iter().map(|spec| self.tunnel_info(context, spec)).collect();
        context.emit(ID, TunnelEvent::List(rows));
    }

    fn announce_tunnel(&self, context: &Context<'_>, key: &TunnelKey) {
        if let Some(spec) = self.tunnels.get(key) {
            context.emit(ID, TunnelEvent::Status { key: key.clone(), status: self.tunnel_status(context, spec) });
        }
    }

    fn refuse_protected_tunnels(&self, context: &Context<'_>) -> bool {
        let protected = self.tunnels.is_protected();
        if protected {
            context.report(Severity::Error, i18n::text("tunnels.protected"));
        }
        protected
    }

    pub(crate) fn save_tunnels(&self, context: &Context<'_>) {
        if let Err(err) = config::save_to(&self.file, &self.tunnels) {
            context.report(Severity::Error, format!("{err:#}"));
        }
    }

    fn tunnel_failed(&mut self, context: &Context<'_>, key: &TunnelKey, message: Message) {
        self.run.outcome.insert(key.clone(), TunnelStatus::Failed(message.clone()));
        context.report(Severity::Error, message);
        self.announce_tunnel(context, key);
    }

    pub(crate) fn save_tunnel(&mut self, context: &Context<'_>, original: Option<TunnelKey>, spec: TunnelSpec) {
        let key = spec.key();
        match self.tunnels.upsert(original.as_ref(), spec) {
            Ok(()) => {}
            Err(TunnelsError::Protected) => {
                self.refuse_protected_tunnels(context);
                return;
            }
            Err(TunnelsError::Duplicate) => {
                let values = [("name", key.name.as_str()), ("connection", key.connection.as_str())];
                context.report(Severity::Error, i18n::text_with("tunnels.duplicate", &values));
                return;
            }
            Err(TunnelsError::Invalid(error)) => {
                let values = [("name", key.name.as_str()), ("reason", &spec_error_text(error))];
                context.report(Severity::Error, i18n::text_with("tunnels.invalid", &values));
                return;
            }
        }
        if let Some(old) = original.filter(|old| *old != key) {
            self.rekey_tunnel(&old, &key);
        }
        self.save_tunnels(context);
        self.publish_tunnels(context);
    }

    fn rekey_tunnel(&mut self, old: &TunnelKey, new: &TunnelKey) {
        let run = &mut self.run;
        match run.live.remove(old) {
            Some(running @ Live::Running { .. }) => {
                run.live.insert(new.clone(), running);
            }
            Some(Live::Starting { cancel, .. }) => cancel.store(true, Ordering::Relaxed),
            None => {}
        }
        if let Some(outcome) = run.outcome.remove(old) {
            run.outcome.insert(new.clone(), outcome);
        }
        if let Some(stats) = run.last_stats.remove(old) {
            run.last_stats.insert(new.clone(), stats);
        }
        if let Some(handle) = run.pending.remove(old) {
            run.pending.insert(new.clone(), handle);
        }
    }

    pub(crate) fn delete_tunnel(&mut self, context: &Context<'_>, key: &TunnelKey) {
        if self.tunnels.get(key).is_none() || self.refuse_protected_tunnels(context) {
            return;
        }
        self.stop_tunnel(context, key);
        self.tunnels.remove(key);
        let run = &mut self.run;
        run.outcome.remove(key);
        run.last_stats.remove(key);
        run.pending.remove(key);
        self.save_tunnels(context);
        self.publish_tunnels(context);
    }

    pub(crate) fn start_tunnel(&mut self, context: &Context<'_>, key: &TunnelKey) {
        let Some(spec) = self.tunnels.get(key).cloned() else {
            let values = [("name", key.name.as_str()), ("connection", key.connection.as_str())];
            context.report(Severity::Warning, i18n::text_with("tunnels.unknown", &values));
            return;
        };
        if self.run.live.contains_key(key) {
            return;
        }
        let Some(session) = context.session_for(&spec.connection) else {
            let values = [("connection", spec.connection.as_str()), ("name", spec.name.as_str())];
            context.report(Severity::Warning, i18n::text_with("tunnels.connect_first", &values));
            self.announce_tunnel(context, key);
            return;
        };
        let Some(forwarder) = context.capability::<Arc<dyn PortForwarder>>(session) else {
            let message = Message::new(i18n::text_with("tunnels.cannot_forward", &[("name", &spec.connection)]));
            self.tunnel_failed(context, key, message);
            return;
        };

        let run = &mut self.run;
        run.outcome.remove(key);
        run.last_stats.remove(key);
        run.next_start += 1;
        let start = run.next_start;
        let cancel = Arc::new(AtomicBool::new(false));
        run.live.insert(key.clone(), Live::Starting { session, start, cancel: cancel.clone() });
        let (finished, next) = oneshot::channel::<()>();
        let previous = run.pending.insert(key.clone(), next);
        let (outbox, task_key) = (context.outbox(), key.clone());
        context.tasks().spawn("tunnel-start", Scope::Session(session), move |_| async move {
            let _finished = finished;
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let result = RunningTunnel::start(&spec, forwarder).await;
            if cancel.load(Ordering::Relaxed) {
                if let Ok(tunnel) = result {
                    tunnel.stop().await;
                }
                return;
            }
            outbox(Envelope::new(ID, TunnelCommand::Started { key: task_key, session, start, result }));
        });
        self.announce_tunnel(context, key);
    }

    pub(crate) fn tunnel_started(
        &mut self, context: &Context<'_>, key: TunnelKey, session: SessionId, start: u64,
        result: Result<RunningTunnel, StartError>,
    ) {
        let current = matches!(
            self.run.live.get(&key),
            Some(Live::Starting { session: waiting, start: number, .. }) if *waiting == session && *number == start
        );
        match result {
            Ok(tunnel) if !current => self.stop_in_background(context, &key, tunnel),
            Err(_) if !current => {}
            Ok(tunnel) => {
                let local = tunnel.local_addr().to_string();
                self.run.live.insert(key.clone(), Live::Running { session, tunnel });
                self.start_stats_ticker(context);
                context.info(i18n::text_with("tunnels.listening", &[("name", &key.name), ("address", &local)]));
                self.announce_tunnel(context, &key);
            }
            Err(error) => {
                self.run.live.remove(&key);
                let text = match error {
                    StartError::Invalid(error) => {
                        let values = [("name", key.name.as_str()), ("reason", &spec_error_text(error))];
                        i18n::text_with("tunnels.invalid", &values)
                    }
                    StartError::Bind { address, reason } => {
                        i18n::text_with("tunnels.bind_failed", &[("address", &address), ("reason", &reason)])
                    }
                    StartError::RemoteListen { address, reason } => {
                        i18n::text_with("tunnels.remote_listen_failed", &[("address", &address), ("reason", &reason)])
                    }
                };
                self.tunnel_failed(context, &key, Message::new(text));
            }
        }
    }

    fn stop_in_background(&mut self, context: &Context<'_>, key: &TunnelKey, tunnel: RunningTunnel) {
        let (finished, next) = oneshot::channel::<()>();
        let previous = self.run.pending.insert(key.clone(), next);
        context.tasks().spawn("tunnel-stop", Scope::Background, move |_| async move {
            let _finished = finished;
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            tunnel.stop().await;
        });
    }

    fn end_live(&mut self, context: &Context<'_>, key: &TunnelKey, live: Live, outcome: TunnelStatus) {
        match live {
            Live::Running { tunnel, .. } => {
                self.run.last_stats.insert(key.clone(), tunnel.stats());
                self.stop_in_background(context, key, tunnel);
            }
            Live::Starting { cancel, .. } => cancel.store(true, Ordering::Relaxed),
        }
        match outcome {
            TunnelStatus::Stopped => self.run.outcome.remove(key),
            other => self.run.outcome.insert(key.clone(), other),
        };
        self.announce_tunnel(context, key);
        self.stop_stats_ticker_when_idle();
    }

    pub(crate) fn stop_tunnel(&mut self, context: &Context<'_>, key: &TunnelKey) {
        if let Some(live) = self.run.live.remove(key) {
            self.end_live(context, key, live, TunnelStatus::Stopped);
        }
    }

    pub(crate) fn restart_tunnel(&mut self, context: &Context<'_>, key: &TunnelKey) {
        self.stop_tunnel(context, key);
        self.start_tunnel(context, key);
    }

    pub(crate) fn stop_tunnels_of(&mut self, context: &Context<'_>, session: SessionId) {
        let keys: Vec<TunnelKey> =
            self.run.live.iter().filter(|(_, live)| live.session() == session).map(|(key, _)| key.clone()).collect();
        let stopped = keys.len();
        for key in keys {
            if let Some(live) = self.run.live.remove(&key) {
                self.end_live(context, &key, live, TunnelStatus::Lost);
            }
        }
        if stopped > 0 {
            context.info(i18n::plural("connection.tunnels_stopped", stopped));
        }
        self.publish_tunnels(context);
    }

    pub(crate) fn tunnels_connected(&mut self, context: &Context<'_>, connection: &str) {
        let keys: Vec<TunnelKey> = self.tunnels.for_connection(connection).iter().map(|spec| spec.key()).collect();
        for key in &keys {
            if self.run.outcome.get(key) == Some(&TunnelStatus::Lost) {
                self.run.outcome.remove(key);
            }
        }
        let automatic: Vec<TunnelKey> =
            self.tunnels.for_connection(connection).iter().filter(|spec| spec.auto_start).map(|s| s.key()).collect();
        for key in automatic {
            self.start_tunnel(context, &key);
        }
        self.publish_tunnels(context);
    }

    pub(crate) fn tunnels_connection_renamed(&mut self, context: &Context<'_>, old: &str, new: &str) {
        if self.tunnels.for_connection(old).is_empty() || self.refuse_protected_tunnels(context) {
            return;
        }
        let keys: Vec<TunnelKey> = self.tunnels.for_connection(old).iter().map(|spec| spec.key()).collect();
        for key in keys {
            let renamed = TunnelKey { connection: new.to_string(), name: key.name.clone() };
            self.rekey_tunnel(&key, &renamed);
        }
        self.tunnels.rename_connection(old, new);
        self.save_tunnels(context);
        self.publish_tunnels(context);
    }

    pub(crate) fn tunnels_connection_deleted(&mut self, context: &Context<'_>, connection: &str) {
        if self.tunnels.for_connection(connection).is_empty() || self.refuse_protected_tunnels(context) {
            return;
        }
        for spec in self.tunnels.remove_connection(connection) {
            let key = spec.key();
            if let Some(live) = self.run.live.remove(&key) {
                self.end_live(context, &key, live, TunnelStatus::Stopped);
            }
            let run = &mut self.run;
            run.outcome.remove(&key);
            run.last_stats.remove(&key);
            run.pending.remove(&key);
        }
        self.save_tunnels(context);
        self.publish_tunnels(context);
    }

    fn start_stats_ticker(&mut self, context: &Context<'_>) {
        if self.run.ticker.is_some() {
            return;
        }
        let outbox = context.outbox();
        let cancel = context.tasks().spawn("tunnel-stats", Scope::Background, move |cancel| async move {
            while wait_unless_cancelled(STATS_INTERVAL, &cancel).await {
                outbox(Envelope::new(ID, TunnelCommand::Tick));
            }
        });
        self.run.ticker = Some(cancel);
    }

    fn stop_stats_ticker_when_idle(&mut self) {
        let running = self.run.live.values().any(|live| matches!(live, Live::Running { .. }));
        if !running && let Some(cancel) = self.run.ticker.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn tunnel_tick(&mut self, context: &Context<'_>) {
        let batch: Vec<(TunnelKey, StatsSnapshot)> = self
            .run
            .live
            .iter()
            .filter_map(|(key, live)| match live {
                Live::Running { tunnel, .. } => Some((key.clone(), tunnel.stats())),
                Live::Starting { .. } => None,
            })
            .collect();
        for (key, stats) in &batch {
            self.run.last_stats.insert(key.clone(), *stats);
        }
        if batch.is_empty() {
            self.stop_stats_ticker_when_idle();
        } else {
            context.emit(ID, TunnelEvent::Stats(batch));
        }
    }

    fn desk(&mut self, context: &Context<'_>, desk: &TunnelDesk) {
        match &desk.action {
            TunnelDeskAction::List => {
                let listed: String = self
                    .tunnels
                    .iter()
                    .filter(|spec| spec.connection == desk.connection)
                    .map(|spec| tunnel_line(spec, &self.tunnel_status(context, spec)))
                    .collect();
                let listed = if listed.is_empty() { "no saved tunnels\n".to_string() } else { listed };
                desk.answer(Ok(listed));
            }
            TunnelDeskAction::Open(request) => {
                desk.answer(self.open_tunnel(context, desk.connection.clone(), request.clone()));
            }
        }
    }

    fn open_tunnel(
        &mut self, context: &Context<'_>, connection: String, request: TunnelRequest,
    ) -> Result<String, String> {
        let spec = tunnel_spec(connection, request).ok_or("the tunnel needs a host and port")?;
        let key = spec.key();
        self.tunnels.upsert(None, spec).map_err(|error| match error {
            TunnelsError::Protected => "the tunnels file cannot be changed".to_string(),
            TunnelsError::Duplicate => "a tunnel with that name already exists".to_string(),
            TunnelsError::Invalid(error) => error.to_string(),
        })?;
        self.save_tunnels(context);
        self.publish_tunnels(context);
        self.start_tunnel(context, &key);
        Ok("the tunnel was saved and is starting; inspect_tunnel shows whether it runs".to_string())
    }
}

pub(crate) fn tunnel_spec(connection: String, request: TunnelRequest) -> Option<TunnelSpec> {
    let listen = Listen { address: std::net::Ipv4Addr::LOCALHOST.into(), port: request.listen_port };
    let target = request.target.map(|(host, port)| Endpoint { host, port });
    let kind = match request.way {
        TunnelWay::Local => Kind::Local { listen, target: target? },
        TunnelWay::Socks => Kind::Dynamic { listen },
        TunnelWay::Remote => Kind::Remote { listen, target: target? },
    };
    Some(TunnelSpec { connection, name: request.name, kind, allow_external: false, auto_start: false })
}

fn tunnel_line(spec: &TunnelSpec, status: &TunnelStatus) -> String {
    let way = |listen: &Listen| format!("{}:{}", listen.address, listen.port);
    let path = match &spec.kind {
        Kind::Local { listen, target } => {
            format!("kind=local listen={} target={}:{}", way(listen), target.host, target.port)
        }
        Kind::Dynamic { listen } => format!("kind=socks listen={}", way(listen)),
        Kind::Remote { listen, target } => {
            format!("kind=remote listen={} target={}:{}", way(listen), target.host, target.port)
        }
    };
    let state = match status {
        TunnelStatus::Starting => "starting".to_string(),
        TunnelStatus::Running { .. } => "running".to_string(),
        TunnelStatus::Stopped => "stopped".to_string(),
        TunnelStatus::Offline => "offline".to_string(),
        TunnelStatus::Failed(message) => format!("failed: {message}"),
        TunnelStatus::Lost => "lost".to_string(),
    };
    format!("name={} {path} state={state}\n", spec.name)
}

impl Feature for TunnelsFeature {
    fn id(&self) -> porthmos_kernel::FeatureId {
        ID
    }

    fn started(&mut self, context: &Context<'_>) {
        self.publish_tunnels(context);
    }

    fn handle_command(&mut self, context: &Context<'_>, command: Envelope) {
        if let Some(desk) = command.payload::<TunnelDesk>() {
            return self.desk(context, desk);
        }
        match command.take::<TunnelCommand>() {
            Ok(TunnelCommand::Save { original, spec }) => self.save_tunnel(context, original, *spec),
            Ok(TunnelCommand::Delete { key }) => self.delete_tunnel(context, &key),
            Ok(TunnelCommand::Start { key }) => self.start_tunnel(context, &key),
            Ok(TunnelCommand::Stop { key }) => self.stop_tunnel(context, &key),
            Ok(TunnelCommand::Restart { key }) => self.restart_tunnel(context, &key),
            Ok(TunnelCommand::Started { key, session, start, result }) => {
                self.tunnel_started(context, key, session, start, result)
            }
            Ok(TunnelCommand::Tick) => self.tunnel_tick(context),
            Err(other) => tracing_unknown(&other),
        }
    }

    fn summary(&self) -> Summary {
        let rows: Vec<TunnelInfo> = self
            .tunnels
            .iter()
            .filter_map(|spec| {
                let status = match self.run.live.get(&spec.key())? {
                    Live::Starting { .. } => TunnelStatus::Starting,
                    Live::Running { tunnel, .. } => TunnelStatus::Running { local: tunnel.local_addr() },
                };
                Some(TunnelInfo { spec: spec.clone(), status, stats: StatsSnapshot::default() })
            })
            .collect();
        let mut summary = crate::summarize(&rows);
        summary.total = self.tunnels.iter().count();
        summary
    }

    fn session_connected(&mut self, context: &Context<'_>, _session: SessionId, connection: &str) {
        self.tunnels_connected(context, connection);
    }

    fn session_closed(&mut self, context: &Context<'_>, session: SessionId) {
        self.stop_tunnels_of(context, session);
    }

    fn session_lost(&mut self, context: &Context<'_>, session: SessionId) {
        self.stop_tunnels_of(context, session);
    }

    fn connection_renamed(&mut self, context: &Context<'_>, old: &str, new: &str) {
        self.tunnels_connection_renamed(context, old, new);
    }

    fn connection_deleted(&mut self, context: &Context<'_>, connection: &str) {
        self.tunnels_connection_deleted(context, connection);
    }
}

fn tracing_unknown(_other: &Envelope) {
    debug_assert!(false, "the tunnels feature was sent a message it does not know");
}

#[cfg(test)]
mod tests;

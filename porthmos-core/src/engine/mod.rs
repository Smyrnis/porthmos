mod command;
mod event;
mod features;
mod handlers;
mod host;
mod prompter;
#[cfg(test)]
mod report_guards {
    mod tests;
}
mod session_book;
mod transfer_work;

use crate::i18n;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
    time::{Duration, Instant},
};

pub use command::{
    AgentId, CardAnswer, CardId, CardText, Command, Location, LogId, Passphrase, ProviderKey, RequestId, RunId,
    SessionId, SignInUrl, TerminalId, ToolActor, ToolArguments,
};
pub use event::{
    ApprovalAsk, ApprovalCard, AuditStatus, ContainersState, Event, LogState, MonitorState, PortsState, ProviderStatus,
    RunsAs, ServicesState, SnippetOutcome, SnippetResult, ToolListing, ToolReply, TunnelInfo, TunnelStatus,
};
use host::Host;
use porthmos_vfs::{Environment, FileSystem, Protocol, VfsPath};
use prompter::PendingQuestions;
pub(crate) type Reporter = porthmos_kernel::Reporter<Event>;
use session_book::SessionBook;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::{
    ConnectionState, Message, Paths, Severity,
    config::{
        bookmarks::Bookmarks,
        settings::{EditSettings, TransferSettings},
    },
    history::History,
    preview::PreviewSlot,
    profiles::ConnectionEntry,
    secrets::Secrets,
    tasks::{Scope, Tasks},
    transfer::{
        Direction, JobStatus, TransferOutcome, TransferQueue, TransferSnapshot,
        plan::DirectoryPlan,
        rows::{RowState, ScanInfo},
    },
};

pub(crate) const PROGRESS_SNAPSHOT_INTERVAL: Duration = Duration::from_millis(100);
pub(crate) const PERSIST_INTERVAL: Duration = Duration::from_millis(250);
pub(crate) const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);
pub(crate) const PERSIST_FLUSH_GRACE: Duration = Duration::from_secs(5);
pub(crate) const EDIT_UPLOAD_GRACE: Duration = Duration::from_secs(30);

pub(crate) enum TransferEvent {
    Progress { id: u64, transferred: u64 },
    Finished { id: u64, outcome: TransferOutcome },
    Failed { id: u64, message: Message },
    PlanReady { batch_id: u64, session_id: u64, direction: Direction, plan: DirectoryPlan },
    PlanFailed { batch_id: u64, message: Message },
    PlanCancelled { batch_id: u64, session_id: u64, direction: Direction },
    PartialsRemoved { session_id: u64 },
    TimesNotKept { id: u64 },
    PermissionsNotKept { id: u64 },
    SourceRemoved { id: u64 },
    SourceRemovalFailed { id: u64, message: Message },
    SourceRemovalCancelled { id: u64 },
    MovedFoldersRemoved { session_id: u64, direction: Direction, removed: usize },
    SyncPlanReady { batch_id: u64, plan: crate::sync::SyncPlan },
    SyncCancelled { batch_id: u64 },
    SyncFailed { batch_id: u64, message: Message },
    SyncFoldersReady { batch_id: u64, session_id: u64, direction: Direction, plan: DirectoryPlan },
}

pub(crate) enum Internal {
    Connected {
        entry: ConnectionEntry,
        protocol: Arc<dyn Protocol>,
        fs: Arc<dyn FileSystem>,
        typed: Option<prompter::TypedPassword>,
    },
    ConnectFailed {
        name: String,
        message: Message,
        retryable: bool,
    },
    ReconnectDue {
        name: String,
        attempt: u32,
    },
    ProcessChanged {
        session: SessionId,
        ended: Option<u32>,
    },
    Transfer(TransferEvent),
    Edit(handlers::EditEvent),
    ImportRead {
        import_id: u64,
        result: Result<crate::import::ImportPlan, crate::import::ImportError>,
    },
    Preview {
        slot: crate::preview::PreviewSlot,
        request_id: RequestId,
        name: String,
        result: Result<crate::preview::Preview, Message>,
    },
    PreviewRested {
        request_id: RequestId,
        location: Location,
        path: VfsPath,
    },
    KeyringProbed {
        available: bool,
    },
    AuditVerified(AuditStatus),
    AuditRead {
        records: Vec<porthmos_audit::Record>,
        status: AuditStatus,
    },
    TunnelStarted {
        key: porthmos_tunnel::TunnelKey,
        session: SessionId,
        start: u64,
        result: Result<porthmos_tunnel::RunningTunnel, porthmos_tunnel::StartError>,
    },
    TunnelTick,
    /// A task result or a message from another feature, for the feature the envelope names.
    Feature(porthmos_kernel::Envelope),
    SnippetRan {
        run: RunId,
        connection: String,
        outcome: SnippetOutcome,
    },
    ToolFinished {
        call: RunId,
        generation: u64,
        outcome: Result<ToolReply, Message>,
    },
    AgentReady {
        agent: AgentId,
        generation: u64,
        provider: handlers::KeyedProvider,
    },
    AgentEvent {
        agent: AgentId,
        generation: u64,
        event: porthmos_agent::AgentEvent,
    },
    AgentIdle {
        agent: AgentId,
        generation: u64,
    },
    AgentAsked {
        agent: AgentId,
        generation: u64,
        question: handlers::Question,
        reply: tokio::sync::oneshot::Sender<porthmos_broker::ConsentAnswer>,
    },
    AgentCardExpired {
        agent: AgentId,
        card: CardId,
    },
    Desk(handlers::DeskAction),
    Monitor {
        session: SessionId,
        generation: u64,
        update: handlers::MonitorUpdate,
    },
    Ports {
        session: SessionId,
        generation: u64,
        update: handlers::PortsUpdate,
    },
    Connectivity {
        session: SessionId,
        generation: u64,
        check: porthmos_monitor::Check,
        outcome: porthmos_monitor::CheckOutcome,
    },
    Services {
        session: SessionId,
        generation: u64,
        update: handlers::ServicesUpdate,
    },
    ServiceChanged {
        session: SessionId,
    },
    Containers {
        session: SessionId,
        generation: u64,
        update: handlers::ContainersUpdate,
    },
    Docker {
        session: SessionId,
        generation: u64,
        kind: porthmos_monitor::ResourceKind,
        list: Result<Box<porthmos_monitor::ResourceList>, crate::Message>,
    },
    DockerChanged {
        session: SessionId,
        kind: porthmos_monitor::ResourceKind,
    },
    DockerDetails {
        session: SessionId,
        kind: porthmos_monitor::ResourceKind,
        reference: porthmos_monitor::ResourceRef,
        details: Result<porthmos_monitor::ResourceDetails, crate::Message>,
    },
    ContainersChanged {
        session: SessionId,
    },
    ContainerStats {
        session: SessionId,
        stats: Vec<porthmos_monitor::ContainerStat>,
    },
    ContainerFiles {
        parent: SessionId,
        name: String,
        opened: Result<Arc<dyn FileSystem>, crate::Message>,
    },
    ContainerDetails {
        session: SessionId,
        container: porthmos_monitor::ContainerRef,
        details: Result<Box<porthmos_monitor::ContainerDetails>, crate::Message>,
    },
    Log {
        id: LogId,
        run: u64,
        state: LogState,
    },
    LogEnded {
        id: LogId,
        run: u64,
        state: LogState,
    },
    ServiceStatus {
        session: SessionId,
        unit: String,
        text: String,
    },
    SessionHealth {
        session: SessionId,
        healthy: bool,
    },
    FolderShown {
        location: Location,
        path: VfsPath,
    },
    KeyringDone(handlers::KeyringDone),
    PersistFailed {
        path: PathBuf,
        message: String,
        tag: u64,
    },
    TaskPanicked {
        name: &'static str,
        scope: Scope,
        message: String,
    },
    #[cfg(feature = "update")]
    UpdateCheckDue,
    #[cfg(feature = "update")]
    UpdateProgress {
        version: String,
        downloaded: u64,
        total: u64,
    },
    #[cfg(feature = "update")]
    UpdateStaged {
        manual: bool,
        version: String,
        result: Result<crate::update::Staged, crate::update::StageError>,
    },
    #[cfg(feature = "update")]
    UpdateChecked {
        manual: bool,
        result: Result<crate::update::Outcome, crate::update::CheckError>,
    },
}

pub(crate) struct PlanningScan {
    batch_id: u64,
    session_id: u64,
    direction: Direction,
    display_name: String,
}

pub(crate) struct ConflictReview {
    batch_id: u64,
    session_id: u64,
    direction: Direction,
    plan: DirectoryPlan,
}

pub(crate) struct LiveSession {
    name: String,
    entry: ConnectionEntry,
    protocol: Arc<dyn Protocol>,
    fs: Arc<dyn FileSystem>,
}

struct SearchState {
    generation: Arc<AtomicU64>,
    max_depth: usize,
    max_results: usize,
}

pub(crate) struct Graces {
    pub(crate) shutdown: Duration,
    pub(crate) upload: Duration,
    pub(crate) flush: Duration,
}

impl Default for Graces {
    fn default() -> Self {
        Self { shutdown: SHUTDOWN_GRACE, upload: EDIT_UPLOAD_GRACE, flush: PERSIST_FLUSH_GRACE }
    }
}

pub(crate) struct Engine {
    host: Host,
    events: UnboundedSender<Event>,
    internal: UnboundedSender<Internal>,
    tasks: Tasks,
    reporter: Reporter,
    pub(crate) finished: Option<tokio::sync::watch::Sender<bool>>,
    pub(crate) grace: Graces,
    pub(crate) state_guard: handlers::StateGuard,
    unfinished_saves: handlers::UnfinishedSaves,
    pub(crate) ui_state: crate::state::UiState,
    writer: crate::persist::writer::Writer,
    book: SessionBook,
    questions: PendingQuestions,
    transfers: TransferQueue,
    pub(crate) work: transfer_work::TransferWork,
    search: SearchState,
    bookmarks: Bookmarks,
    pub(crate) tunnels: crate::config::tunnels::Tunnels,
    pub(crate) snippets: crate::config::snippets::Snippets,
    secrets: Secrets,
    pub(crate) audit: Option<porthmos_audit::AuditLog>,
    pub(crate) redaction: crate::config::RedactionSettings,
    last_used: handlers::LastUsedLog,
    reopen: handlers::ReopenState,
    reconnect: handlers::ReconnectState,
    tunnel_run: handlers::TunnelRun,
    features: porthmos_kernel::Features,
    snippet_run: handlers::SnippetRun,
    tool_run: handlers::ToolRun,
    agent_run: handlers::AgentRun,
    agent_settings: crate::config::AgentSettings,
    provider_settings: crate::config::ProviderSettings,
    monitor_run: handlers::MonitorRun,
    ports_run: handlers::Fetches<()>,
    check_run: handlers::Fetches<()>,
    services_run: handlers::Fetches<porthmos_monitor::ServicesSnapshot>,
    containers_run: handlers::Fetches<porthmos_monitor::ContainersSnapshot>,
    listed_containers: std::collections::HashSet<(SessionId, porthmos_monitor::ContainerRef)>,
    details_waiting: std::collections::HashMap<SessionId, Option<porthmos_monitor::ContainerRef>>,
    stats_waiting: std::collections::HashSet<SessionId>,
    docker_run: handlers::Fetches<porthmos_monitor::ResourceList>,
    docker_kind: std::collections::HashMap<SessionId, porthmos_monitor::ResourceKind>,
    listed_projects: std::collections::HashSet<(SessionId, porthmos_monitor::ContainerRef)>,
    logs_run: handlers::LogsRun,
    previews: handlers::PreviewSlots,
    properties: handlers::PropertiesState,
    history: handlers::HistoryLog,
    edit: handlers::EditState,
    keyring: handlers::KeyringState,
    sync: handlers::SyncState,
    import: handlers::ImportState,
    #[cfg_attr(not(feature = "update"), allow(dead_code))]
    update: handlers::UpdateEngine,
}

pub(crate) struct EngineParts {
    pub(crate) paths: Paths,
    pub(crate) env: Environment,
    pub(crate) protocols: Vec<Arc<dyn Protocol>>,
    pub(crate) local_fs: Arc<dyn FileSystem>,
    pub(crate) transfers: TransferSettings,
    pub(crate) bookmarks: Bookmarks,
    pub(crate) tunnels: crate::config::tunnels::Tunnels,
    pub(crate) features: Vec<Box<dyn porthmos_kernel::Feature>>,
    pub(crate) snippets: crate::config::snippets::Snippets,
    pub(crate) secrets: Secrets,
    pub(crate) redaction: crate::config::RedactionSettings,
    pub(crate) agent: crate::config::AgentSettings,
    pub(crate) providers: crate::config::ProviderSettings,
    pub(crate) history: History,
    pub(crate) last_used: crate::last_used::LastUsed,
    pub(crate) edit: EditSettings,
    pub(crate) search: crate::config::SearchSettings,
    pub(crate) update: crate::config::UpdateSettings,
    pub(crate) reopen: crate::config::ReopenMode,
    pub(crate) reconnect: bool,
    pub(crate) update_record: crate::update::record::UpdateRecord,
    pub(crate) updater: Option<crate::update::SharedUpdater>,
    pub(crate) update_timing: crate::update::UpdateTiming,
    pub(crate) executable: Option<PathBuf>,
    #[cfg(feature = "update")]
    pub(crate) identity: crate::update::AppIdentity,
    pub(crate) publish_interval: Duration,
    pub(crate) persist_interval: Duration,
}

impl Engine {
    pub(crate) fn new(parts: EngineParts, events: UnboundedSender<Event>, internal: UnboundedSender<Internal>) -> Self {
        let waiting = events.clone();
        parts.secrets.on_waiting(move |waiting_now| {
            let _ = waiting.send(Event::KeyringWaiting { waiting: waiting_now });
        });
        let panics = internal.clone();
        let tasks = Tasks::new(move |name, scope, message| {
            let _ = panics.send(Internal::TaskPanicked { name, scope, message });
        });
        let failures = internal.clone();
        let writer = crate::persist::writer::Writer::new(tasks.clone(), parts.persist_interval, move |failure| {
            let _ = failures.send(Internal::PersistFailed {
                path: failure.path,
                message: failure.message,
                tag: failure.tag,
            });
        });
        let reporter = Reporter::new(events.clone());
        let agent_run = handlers::AgentRun::new(parts.secrets.clone(), reporter.clone(), &parts.paths.state_dir);
        Self {
            host: Host::new(parts.paths, parts.env, parts.protocols, parts.local_fs),
            events,
            internal,
            tasks,
            reporter,
            finished: None,
            grace: Graces::default(),
            state_guard: handlers::StateGuard::default(),
            unfinished_saves: handlers::UnfinishedSaves::default(),
            ui_state: crate::state::UiState::default(),
            writer,
            book: SessionBook::default(),
            questions: PendingQuestions::default(),
            transfers: TransferQueue::new(),
            work: transfer_work::TransferWork::new(
                parts.publish_interval,
                parts.transfers.max_parallel,
                parts.transfers.on_conflict,
            ),
            search: SearchState {
                generation: Arc::new(AtomicU64::new(0)),
                max_depth: parts.search.max_depth,
                max_results: parts.search.max_results,
            },
            bookmarks: parts.bookmarks,
            tunnels: parts.tunnels,
            snippets: parts.snippets,
            secrets: parts.secrets,
            audit: None,
            redaction: parts.redaction,
            last_used: handlers::LastUsedLog::new(parts.last_used),
            reopen: handlers::ReopenState::new(parts.reopen),
            reconnect: handlers::ReconnectState::new(parts.reconnect),
            tunnel_run: handlers::TunnelRun::default(),
            features: porthmos_kernel::Features::new(parts.features),
            snippet_run: handlers::SnippetRun::default(),
            tool_run: handlers::ToolRun::new(parts.agent.commands.clone()),
            agent_run,
            agent_settings: parts.agent,
            provider_settings: parts.providers,
            monitor_run: handlers::MonitorRun::default(),
            ports_run: handlers::Fetches::default(),
            check_run: handlers::Fetches::default(),
            services_run: handlers::Fetches::default(),
            containers_run: handlers::Fetches::default(),
            listed_containers: std::collections::HashSet::new(),
            details_waiting: std::collections::HashMap::new(),
            stats_waiting: std::collections::HashSet::new(),
            docker_run: handlers::Fetches::default(),
            docker_kind: std::collections::HashMap::new(),
            listed_projects: std::collections::HashSet::new(),
            logs_run: handlers::LogsRun::default(),
            previews: handlers::PreviewSlots::default(),
            properties: handlers::PropertiesState::default(),
            history: handlers::HistoryLog::new(parts.history),
            edit: handlers::EditState::new(parts.edit),
            keyring: handlers::KeyringState::default(),
            sync: handlers::SyncState::default(),
            import: handlers::ImportState::default(),
            update: handlers::UpdateEngine::new(
                parts.update,
                parts.update_record,
                parts.updater,
                parts.update_timing,
                parts.executable,
                #[cfg(feature = "update")]
                parts.identity,
            ),
        }
    }

    pub(crate) async fn run(
        mut self, mut commands: UnboundedReceiver<Command>, mut internal: UnboundedReceiver<Internal>,
    ) {
        loop {
            let flush_at = self.flush_deadline();
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Shutdown) | None => break,
                    Some(command) => self.handle_command(command),
                },
                Some(done) = internal.recv() => self.handle_internal(done),
                () = sleep_until_or_pending(flush_at) => self.publish_transfers(),
            }
        }
        if self.work.transfers_dirty {
            self.publish_transfers();
        }
        self.shutdown_work(&mut internal).await;
    }

    fn apply_late_result(&mut self, done: Internal) {
        match done {
            Internal::KeyringDone(done) => self.finish_keyring_job(done),
            Internal::Edit(event @ handlers::EditEvent::Uploaded { .. }) => self.handle_edit_event(event),
            Internal::PersistFailed { path, message, tag } => self.persist_failed(path, message, tag),
            _ => {}
        }
    }

    async fn apply_results_until<F: std::future::Future>(
        &mut self, internal: &mut UnboundedReceiver<Internal>, future: F,
    ) {
        tokio::pin!(future);
        loop {
            tokio::select! {
                _ = &mut future => break,
                Some(done) = internal.recv() => self.apply_late_result(done),
            }
        }
    }

    async fn shutdown_work(&mut self, internal: &mut UnboundedReceiver<Internal>) {
        self.save_unfinished_transfers();
        self.cancel_all_work();
        self.tasks.cancel_all();
        self.record_interrupted();
        let _ = tokio::time::timeout(self.grace.flush, self.writer.flush()).await;
        self.writer.close();
        self.keyring.close_queue();
        let tasks = self.tasks.clone();
        if tasks.live_names().contains(&"edit-upload") {
            self.apply_results_until(internal, tasks.wait_for_name("edit-upload", self.grace.upload)).await;
        }
        self.apply_results_until(internal, tasks.shutdown(self.grace.shutdown)).await;
        while let Ok(done) = internal.try_recv() {
            self.apply_late_result(done);
        }
        if let Some(finished) = self.finished.take() {
            let _ = finished.send(true);
        }
    }

    pub(crate) fn handle_command(&mut self, command: Command) {
        match command {
            Command::Connect { profile } => self.connect(&profile),
            Command::ReopenConnections => self.reopen_connections(),
            Command::ActiveConnection { session } => self.remember_active_connection(session),
            Command::SetReopenMode { mode } => self.set_reopen_mode(mode),
            Command::SetReconnect { enabled } => self.set_reconnect(enabled),
            Command::Disconnect { session } => {
                self.stop_reconnecting_session(session);
                self.disconnect(session);
            }
            Command::TestConnection { test_id, original, draft } => self.test_connection(test_id, original, *draft),
            Command::CancelTest => self.cancel_test(),
            Command::Answer { request_id, answer, save } => self.questions.answer(request_id, answer, save),
            Command::PrepareShell { session, directory } => self.prepare_shell(session, directory),
            Command::PrepareLocalShell { directory } => self.prepare_local_shell(&directory),
            Command::OpenTerminal { id, session, size } => self.open_terminal(id, session, size),
            Command::OpenContainerShell { id, session, container, size } => {
                self.open_container_shell(id, session, &container, size)
            }
            Command::ListKeys => self.list_keys(),
            Command::GenerateKey { kind, name, comment, passphrase } => {
                self.generate_key(kind, name, comment, passphrase)
            }
            Command::ImportKey { path, name, passphrase } => self.import_key(path, name, passphrase),
            Command::SetConnectionIdentity { connection, path } => self.set_connection_identity(&connection, path),
            Command::InstallKey { connection, public_line } => self.install_key(connection, public_line),
            Command::ListAuthorizedKeys { connection } => self.list_authorized_keys(connection),
            Command::RemoveAuthorizedKey { connection, fingerprint } => {
                self.remove_authorized_key(connection, fingerprint)
            }
            Command::SaveSnippet { original, snippet } => self.save_snippet(original, *snippet),
            Command::DeleteSnippet { name } => self.delete_snippet(&name),
            Command::ImportSnippets { path } => self.import_snippets(&path),
            Command::ExportSnippets { path } => self.export_snippets(&path),
            Command::RunSnippet { run, command, connections } => self.run_snippet(run, command, connections),
            Command::CancelSnippetRun { run, connection } => self.cancel_snippet_run(run, connection),
            Command::RunTool { call, actor, connection, tool, arguments } => {
                self.run_tool(call, actor, connection, tool, arguments)
            }
            Command::CancelTool { call } => self.cancel_tool(call),
            Command::ListTools { actor } => self.list_tools(&actor),
            Command::AgentSend { agent, session, text, mode, model } => {
                self.agent_send(agent, session, text, mode, model)
            }
            Command::AgentCancel { agent } => self.agent_cancel(agent),
            Command::AgentReset { agent } => self.agent_reset(agent),
            Command::ListConversations { connection } => self.list_conversations(connection),
            Command::OpenConversation { agent, session, id } => self.open_conversation(agent, session, id),
            Command::DeleteConversation { connection, id } => self.delete_conversation(connection, id),
            Command::RenameConversation { connection, id, title } => self.rename_conversation(connection, id, title),
            Command::AgentDecide { agent, card, answer, reason, sudo_password } => {
                self.agent_decide(agent, card, answer, reason, sudo_password)
            }
            Command::SetProviderKey { provider, key } => self.set_provider_key(provider, key),
            Command::SetAgentSettings { provider, model } => self.set_agent_settings(provider, &model),
            Command::SetEndpoint { provider, address, runs_here, context_window } => {
                let settings = crate::config::EndpointSettings { address, runs_here, context_window };
                self.provider_settings.set(provider, settings);
            }
            Command::RemoveProvider { provider } => self.remove_provider(provider),
            Command::ListProviders => self.list_providers(),
            Command::ListModels { provider, request } => self.list_models(provider, request),
            Command::ChatGptSignIn => self.chatgpt_sign_in(),
            Command::ChatGptSignOut => self.chatgpt_sign_out(),
            Command::CopilotSignIn { download_confirmed } => self.copilot_sign_in(download_confirmed),
            Command::CopilotCancel => self.copilot_cancel(),
            Command::CopilotSignOut { remove_runtime } => self.copilot_sign_out(remove_runtime),
            Command::Feature(envelope) => self.route_to_feature(&envelope),
            Command::SaveTunnel { original, spec } => self.save_tunnel(original, *spec),
            Command::DeleteTunnel { key } => self.delete_tunnel(&key),
            Command::StartTunnel { key } => self.start_tunnel(&key),
            Command::StopTunnel { key } => self.stop_tunnel(&key),
            Command::RestartTunnel { key } => self.restart_tunnel(&key),
            Command::StartMonitor { session } => self.start_monitor(session),
            Command::RefreshMonitor { session, pair } => self.refresh_monitor(session, pair),
            Command::StopMonitor { session } => self.stop_monitor(session),
            Command::StartPorts { session } => self.start_ports(session),
            Command::RefreshPorts { session } => self.refresh_ports(session),
            Command::StopPorts { session } => self.stop_ports(session),
            Command::CheckConnectivity { session, check } => self.check_connectivity(session, check),
            Command::StartServices { session } => self.start_services(session),
            Command::RefreshServices { session } => self.refresh_services(session),
            Command::StopServices { session } => self.stop_services(session),
            Command::StartContainers { session } => self.start_containers(session),
            Command::RefreshContainers { session } => self.refresh_containers(session),
            Command::StopContainers { session } => self.stop_containers(session),
            Command::ContainerAction { session, container, verb } => self.container_action(session, &container, verb),
            Command::ContainerDetails { session, container } => self.container_details(session, &container),
            Command::ContainerStats { session } => self.container_stats(session),
            Command::OpenContainerFiles { session, container } => self.open_container_files(session, &container),
            Command::ListDocker { session, kind } => self.list_docker(session, kind),
            Command::DockerTask { session, task } => self.docker_task(session, task),
            Command::DockerAction { session, kind, reference, verb } => {
                self.docker_action(session, kind, &reference, verb)
            }
            Command::DockerDetails { session, kind, reference } => self.docker_details(session, kind, &reference),
            Command::StartLog { id, session, source, initial_lines } => {
                self.start_log(id, session, &source, initial_lines)
            }
            Command::StopLog { id } => self.stop_log(id),
            Command::ServiceAction { session, unit, verb } => self.service_action(session, &unit, verb),
            Command::ServiceStatus { session, unit } => self.service_status(session, &unit),
            Command::SignalProcess { session, pid, name, signal } => self.signal_process(session, pid, &name, signal),
            Command::ReniceProcess { session, pid, name, nice } => self.renice_process(session, pid, &name, nice),
            Command::RememberPanel { kind, settings } => self.remember_panel(kind, &settings),
            Command::RememberOpenGroups { groups } => self.remember_open_groups(groups),
            Command::RememberTwoPanes { shown } => self.remember_two_panes(shown),
            Command::List { location, path } => self.list(location, path),
            Command::Reveal { location, path } => self.reveal(location, path),
            Command::Navigate { location, from, to } => self.navigate(location, &from, to),
            Command::GoToPath { location, from, text } => self.go_to_path(location, from, text),
            Command::CompletePath { location, from, text } => self.complete_path(location, from, text),
            Command::CreateDir { location, path } => self.create_dir(location, path),
            Command::Rename { location, from, to } => self.rename(location, from, to),
            Command::Delete { location, paths } => self.delete(location, paths),
            Command::SetPermissions { location, paths, mode, recursive } => {
                self.set_permissions(location, paths, mode, recursive)
            }
            Command::CountContents { request_id, location, folders } => {
                self.count_contents(request_id, location, folders);
            }
            Command::CancelCount => self.cancel_count(),
            Command::Measure { request_id, location, paths } => self.measure(request_id, location, paths),
            Command::Checksum { request_id, location, paths } => self.checksum(request_id, location, paths),
            Command::CancelProperties { request_id } => self.cancel_properties(request_id),
            Command::Copy { from, entries, to, dest_dir } => self.copy(from, entries, to, dest_dir),
            Command::Move { from, entries, to, dest_dir } => self.move_entries(from, entries, to, dest_dir),
            Command::SetSpeedLimit { bytes_per_second } => self.set_speed_limit(bytes_per_second),
            Command::Preview { request_id, location, path } => self.preview_now(request_id, location, path),
            Command::PreviewHint { request_id, location, path } => self.hint_preview(request_id, location, path),
            Command::CancelPreview { slot } => self.cancel_preview(slot),
            Command::ResolveConflicts { batch_id, answers } => self.resolve_conflicts(batch_id, answers),
            Command::CancelAllTransfers => self.cancel_all_copies(),
            Command::CancelRow { kind } => self.cancel_row(kind),
            Command::PauseRow { kind } => self.pause_row(kind),
            Command::ResumeRow { kind } => self.resume_row(kind),
            Command::ReorderRow { kind, earlier } => self.reorder_row(kind, earlier),
            Command::RetryRow { kind } => self.retry_row(kind),
            Command::ClearFinished => self.clear_finished_rows(),
            Command::CheckForUpdate { manual } => self.check_for_update(manual),
            Command::Search { request_id, location, root, pattern } => self.search(request_id, location, root, pattern),
            Command::CancelSearch => self.cancel_search(),
            Command::ListProfiles => self.list_profiles(),
            Command::VerifyAudit => self.verify_audit(),
            Command::ReadAudit => self.read_audit(),
            Command::SetCommandRules { rules } => self.set_command_rules(rules),
            Command::SetRedaction { redaction } => self.redaction = redaction,
            Command::SetAgentPolicies { policies } => self.agent_settings.policies = policies,
            Command::SaveProfile { original, draft } => self.save_profile(original, *draft),
            Command::DeleteProfile { name } => self.delete_profile(&name),
            Command::SaveSshLabels { name, group, tags, environment, local_model_only, color, policy } => {
                self.save_ssh_labels(&name, &group, &tags, &environment, local_model_only, &color, &policy)
            }
            Command::MoveSshLabels { from, to } => self.move_ssh_labels(&from, &to),
            Command::ForgetSshLabels { name } => self.forget_ssh_labels(&name),
            Command::RememberSaveChoice { save } => self.remember_save_choice(save),
            Command::ForgetSshPassword { alias } => self.forget_ssh_password(&alias),
            Command::AddBookmark { label, location, path } => self.add_bookmark(label, location, path),
            Command::RemoveBookmark { index } => self.remove_bookmark(index),
            Command::ListHistory => self.publish_history(),
            Command::ClearHistory => self.clear_history(),
            Command::EditFile { location, path } => self.edit_file(location, path),
            Command::FinishEdit { edit_id, exit } => self.finish_edit(edit_id, exit),
            Command::ResolveEdit { edit_id, choice } => self.resolve_edit(edit_id, choice),
            Command::ShowEditDiff { edit_id } => self.show_edit_diff(edit_id),
            Command::StartSync { session, local_dir, remote_dir, options } => {
                self.start_sync(session, local_dir, remote_dir, options)
            }
            Command::RunSync { sync_id, choices } => self.run_sync(sync_id, choices),
            Command::CancelSync { sync_id } => self.cancel_sync(sync_id),
            Command::ReadImport { import_id, source, path } => self.read_import(import_id, source, path),
            Command::RunImport { import_id, rows } => self.run_import(import_id, rows),
            Command::CancelImport { import_id } => self.cancel_import(import_id),
            Command::Shutdown => {}
        }
        self.process_row_changes();
        self.publish_edit_busy();
        self.request_publish();
    }

    fn recover_from_panic(&mut self, name: &'static str, scope: Scope, message: &str) {
        tracing::error!(target: "porthmos::tasks", task = name, "{message}");
        let failed = i18n::text_with("engine.task_failed", &[("name", name)]);
        match scope {
            Scope::Transfer(id) if self.transfers.get(id).is_some_and(|job| job.status == JobStatus::InProgress) => {
                self.handle_transfer_event(TransferEvent::Failed { id, message: Message::from(failed) });
            }
            Scope::Planning(batch_id) if self.sync.is_scanning(batch_id) => {
                self.sync_failed(batch_id, Message::from(failed))
            }
            Scope::Planning(batch_id) if self.work.planning.iter().any(|scan| scan.batch_id == batch_id) => {
                self.handle_transfer_event(TransferEvent::PlanFailed { batch_id, message: Message::from(failed) });
            }
            Scope::Edit(edit_id) if self.edit_in_progress(edit_id) => self.fail_edit(edit_id, &failed),
            #[cfg(feature = "update")]
            _ if matches!(name, "update-check" | "update-stage") => self.update_task_panicked(),
            _ => self.announce(Severity::Error, failed),
        }
    }

    pub(crate) fn handle_internal(&mut self, done: Internal) {
        match done {
            Internal::Connected { entry, protocol, fs, typed } => self.finish_connect(entry, protocol, fs, typed),
            Internal::ReconnectDue { name, attempt } => self.reconnect_due(name, attempt),
            Internal::ProcessChanged { session, ended } => {
                if let Some(pid) = ended {
                    self.emit(Event::ProcessEnded { session, pid });
                }
                self.refresh_monitor(session, false);
            }
            Internal::ConnectFailed { name, message, retryable } => {
                self.book.connecting.remove(&name);
                self.snippet_connect_failed(&name, &message);
                self.connect_failed(name.clone(), message);
                self.reconnect_failed(&name, retryable);
                self.reopen_progressed(&name);
            }
            Internal::Edit(event) => self.handle_edit_event(event),
            Internal::ImportRead { import_id, result } => self.import_read_finished(import_id, result),
            Internal::Preview { slot, request_id, name, result } => self.finish_preview(slot, request_id, name, result),
            Internal::PreviewRested { request_id, location, path } => {
                if self.previews.pane.hint.take() == Some(request_id) {
                    self.start_preview(PreviewSlot::Pane, request_id, location, path);
                }
            }
            Internal::KeyringProbed { available } => self.emit(Event::KeyringStatus { available }),
            Internal::AuditVerified(status) => self.emit(Event::AuditVerified(status)),
            Internal::AuditRead { records, status } => self.emit(Event::AuditRead { records, status }),
            Internal::TunnelStarted { key, session, start, result } => self.tunnel_started(key, session, start, result),
            Internal::TunnelTick => self.tunnel_tick(),
            Internal::Feature(envelope) => self.route_to_feature(&envelope),
            Internal::Desk(action) => self.desk_action(action),
            Internal::SnippetRan { run, connection, outcome } => self.snippet_ran(run, connection, outcome),
            Internal::ToolFinished { call, generation, outcome } => self.tool_finished(call, generation, outcome),
            Internal::AgentReady { agent, generation, provider } => self.agent_ready(agent, generation, provider),
            Internal::AgentEvent { agent, generation, event } => self.agent_event(agent, generation, event),
            Internal::AgentIdle { agent, generation } => self.agent_idle(agent, generation),
            Internal::AgentAsked { agent, generation, question, reply } => {
                self.agent_asked(agent, generation, question, reply)
            }
            Internal::AgentCardExpired { agent, card } => self.agent_card_expired(agent, card),
            Internal::Monitor { session, generation, update } => self.monitor_update(session, generation, update),
            Internal::Ports { session, generation, update } => self.ports_update(session, generation, update),
            Internal::Connectivity { session, generation, check, outcome } => {
                self.connectivity_checked(session, generation, check, outcome)
            }
            Internal::Services { session, generation, update } => self.services_update(session, generation, update),
            Internal::ServiceChanged { session } => self.service_changed(session),
            Internal::Containers { session, generation, update } => self.containers_update(session, generation, update),
            Internal::ContainersChanged { session } => self.containers_changed(session),
            Internal::Docker { session, generation, kind, list } => self.docker_listed(session, generation, kind, list),
            Internal::DockerChanged { session, kind } => self.docker_changed(session, kind),
            Internal::DockerDetails { session, kind, reference, details } => {
                self.docker_details_ready(session, kind, reference, details)
            }
            Internal::ContainerDetails { session, container, details } => {
                self.container_details_ready(session, container, details)
            }
            Internal::ContainerStats { session, stats } => self.container_stats_ready(session, stats),
            Internal::ContainerFiles { parent, name, opened } => self.container_files_ready(parent, name, opened),
            Internal::Log { id, run, state } => self.log_progressed(id, run, state),
            Internal::LogEnded { id, run, state } => self.log_ended(id, run, state),
            Internal::ServiceStatus { session, unit, text } => self.service_status_ready(session, unit, text),
            Internal::SessionHealth { session, healthy } => self.session_health_changed(session, healthy),
            Internal::FolderShown { location, path } => self.remember_folder(location, path),
            Internal::KeyringDone(done) => self.finish_keyring_job(done),
            Internal::PersistFailed { path, message, tag } => self.persist_failed(path, message, tag),
            Internal::TaskPanicked { name, scope, message } => self.recover_from_panic(name, scope, &message),
            #[cfg(feature = "update")]
            Internal::UpdateCheckDue => self.update_check_due(),
            #[cfg(feature = "update")]
            Internal::UpdateChecked { manual, result } => self.update_checked(manual, result),
            #[cfg(feature = "update")]
            Internal::UpdateProgress { version, downloaded, total } => {
                self.emit(Event::Update(crate::update::UpdateState::Downloading { version, downloaded, total }))
            }
            #[cfg(feature = "update")]
            Internal::UpdateStaged { manual, version, result } => self.update_staged(manual, version, result),
            Internal::Transfer(TransferEvent::Progress { id, transferred }) => {
                if let Some(mut job) = self.transfers.get_mut(id) {
                    job.transferred_bytes = transferred;
                }
                self.request_publish();
                return;
            }
            Internal::Transfer(event) => self.handle_transfer_event(event),
        }
        self.process_row_changes();
        self.publish_edit_busy();
        self.request_publish();
    }

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub(crate) fn publish_connection_state(&self, name: &str, state: ConnectionState) {
        self.emit(Event::ConnectionState { name: name.to_string(), state });
    }

    #[track_caller]
    pub(crate) fn connect_failed(&self, name: String, message: impl Into<Message>) {
        let message = message.into();
        let severity = if message == crate::connection_cancelled() { Severity::Info } else { Severity::Error };
        self.reporter.log(severity, &message.to_string());
        self.publish_connection_state(&name, ConnectionState::Disconnected);
        self.emit(Event::ConnectFailed { name, message });
    }

    #[track_caller]
    pub(crate) fn profile_rejected(&self, field: Option<&'static str>, message: impl Into<String>) {
        let message = message.into();
        self.reporter.log(Severity::Warning, &message);
        self.emit(Event::ProfileRejected { field, message });
    }

    #[track_caller]
    pub(crate) fn report(&self, severity: Severity, message: impl Into<Message>) {
        self.reporter.report(severity, message);
    }

    pub(crate) fn now(&self) -> chrono::DateTime<chrono::Utc> {
        (self.host.clock)()
    }

    pub(crate) fn persist_failed(&mut self, path: PathBuf, message: String, tag: u64) {
        if path == self.last_used.store.path() {
            self.last_used_write_failed(message);
        } else {
            self.history_write_failed(message, tag);
        }
    }

    pub(crate) fn announce(&self, severity: Severity, message: impl Into<Message>) {
        self.reporter.show(severity, message);
    }

    pub(crate) fn info(&self, message: impl Into<Message>) {
        self.emit(Event::Notice { severity: Severity::Info, message: message.into() });
    }

    fn fs_for(&self, location: Location) -> Option<Arc<dyn FileSystem>> {
        match location {
            Location::Local => Some(self.host.local_fs.clone()),
            Location::Session(id) => self.book.sessions.get(&id).map(|session| session.fs.clone()),
        }
    }

    fn scans(&self) -> Vec<ScanInfo<'_>> {
        self.work
            .planning
            .iter()
            .map(|scan| ScanInfo {
                batch_id: scan.batch_id,
                label: &scan.display_name,
                direction: scan.direction,
                state: RowState::Scanning,
            })
            .chain(self.work.reviews.iter().map(|review| ScanInfo {
                batch_id: review.batch_id,
                label: self.transfers.batch_label(review.batch_id).unwrap_or("copy"),
                direction: review.direction,
                state: RowState::AwaitingAnswer,
            }))
            .collect()
    }

    fn snapshot(&self) -> TransferSnapshot {
        let mut snapshot = TransferSnapshot {
            speed_limit: self.work.speed_limit.get(),
            ..TransferSnapshot::of(&self.transfers, &self.scans())
        };
        snapshot.connections = snapshot
            .rows
            .iter()
            .filter_map(|row| row.session_id)
            .filter(|session_id| !self.book.sessions.contains_key(session_id))
            .map(|session_id| (session_id, self.session_name(session_id)))
            .collect();
        snapshot
    }

    fn publish_transfers(&mut self) {
        self.process_row_changes();
        self.work.transfers_dirty = false;
        self.work.last_progress_publish = Some(Instant::now());
        let snapshot = self.snapshot();
        if snapshot != self.work.published {
            self.work.published = snapshot.clone();
            self.emit(Event::TransfersChanged(snapshot));
        }
        self.save_unfinished_when_changed();
    }

    fn request_publish(&mut self) {
        let due = self.work.publish_interval.is_zero()
            || self
                .work
                .last_progress_publish
                .is_none_or(|published_at| published_at.elapsed() >= self.work.publish_interval);
        if due {
            self.publish_transfers();
        } else {
            self.work.transfers_dirty = true;
        }
    }

    fn flush_deadline(&self) -> Option<Instant> {
        if !self.work.transfers_dirty {
            return None;
        }
        self.work.last_progress_publish.map(|published_at| published_at + self.work.publish_interval)
    }
}

async fn sleep_until_or_pending(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests;

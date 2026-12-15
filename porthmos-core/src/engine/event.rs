use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, sync::Arc};

use chrono::{DateTime, Utc};

use crate::conversations::{ConversationInfo, SavedStep};
use porthmos_audit::Record as AuditRecord;
use porthmos_keys::{authorized::Entry as AuthorizedEntry, local::LocalKey};
use porthmos_monitor::{
    ContainerDetails, ContainerRef, ContainersSnapshot, ResourceDetails, ResourceKind, ResourceList, ResourceRef,
};
use porthmos_tunnel::{StatsSnapshot, TunnelKey, TunnelSpec};
use porthmos_vfs::{Entry, Question, ShellInvocation, ShellStream, VfsPath};

use porthmos_agent::AgentEvent;
use porthmos_provider::{Locality, ModelInfo, ProviderId};

use super::{AgentId, CardId, CardText, Location, LogId, RequestId, RunId, SessionId, SignInUrl, TerminalId};
use crate::{
    Completion, ConnectionState, Handover, Message, Severity,
    config::{bookmarks::Bookmark, snippets::Snippet},
    delete_prompt::count::Contents,
    diff::DiffOutcome,
    edit::{EditQuestionKind, EditorCommand},
    history::HistoryEntry,
    import::ImportPlan,
    preview::Preview,
    profiles::ConnectionEntry,
    properties::{Digest, Measured},
    sync::SyncPlan,
    test_connection::TestOutcome,
    transfer::{TransferSnapshot, conflicts::ConflictInfo},
    update::UpdateState,
};

type Details = Result<ResourceDetails, Message>;

#[derive(Debug, Clone, PartialEq)]
pub enum TunnelStatus {
    Stopped,
    Offline,
    Starting,
    Running { local: SocketAddr },
    Failed(Message),
    Lost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TunnelInfo {
    pub spec: TunnelSpec,
    pub status: TunnelStatus,
    pub stats: StatsSnapshot,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SnippetResult {
    pub status: Option<u32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_hidden: usize,
    pub stderr_hidden: usize,
    pub elapsed: std::time::Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SnippetOutcome {
    Connecting,
    Started,
    Finished(SnippetResult),
    TimedOut,
    Cancelled,
    Unsupported(Message),
    ConnectFailed(Message),
    ConnectionLost,
    Failed(Message),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolReply {
    pub text: String,
    pub truncated: bool,
    pub redactions: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolListing {
    pub name: String,
    pub description: String,
    pub schema: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderStatus {
    pub provider: ProviderId,
    pub configured: bool,
    pub has_key: bool,
    pub model: String,
    pub locality: Locality,
}

#[derive(Debug, Clone)]
pub enum MonitorState {
    Snapshot(Box<crate::HealthSnapshot>),
    Unavailable(Message),
    Failing(Message),
}

#[derive(Debug, Clone)]
pub enum PortsState {
    Snapshot(Box<porthmos_monitor::PortsSnapshot>),
    Unavailable(Message),
    Failing(Message),
}

#[derive(Debug, Clone)]
pub enum ContainersState {
    Snapshot(Box<ContainersSnapshot>),
    Unavailable(Message),
    Failing(Message),
}

#[derive(Debug, Clone)]
pub enum ServicesState {
    Snapshot(Box<porthmos_monitor::ServicesSnapshot>),
    Unavailable(Message),
    Failing(Message),
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogState {
    Started,
    Lines { lines: Vec<porthmos_monitor::LogLine>, skipped: u64 },
    Ended(Message),
    Unavailable(Message),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditStatus {
    Intact { records: u64 },
    Recovered { records: u64, faults: Vec<u64> },
    Broken { at_line: u64, reason: String },
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalCard {
    pub id: CardId,
    pub connection: String,
    pub tool: String,
    pub production: bool,
    pub ask: ApprovalAsk,
    pub queued: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunsAs {
    Elevated,
    Root,
    User(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalAsk {
    Run {
        command: CardText,
        caution: Option<porthmos_broker::Caution>,
        rememberable: bool,
        privilege: RunsAs,
        verify: Option<CardText>,
        undo: Option<CardText>,
    },
    Send {
        text: CardText,
        truncated: bool,
        provider: ProviderId,
    },
}

#[derive(Debug, Clone)]
pub enum Event {
    Notice {
        severity: Severity,
        message: Message,
    },
    Connecting {
        name: String,
    },
    ReopenOffer {
        names: Vec<String>,
    },
    FocusConnection {
        name: String,
    },
    Connected {
        session: SessionId,
        name: String,
        shell_available: bool,
    },
    SessionCapabilities {
        session: SessionId,
        preserves_times: bool,
        embedded_shell: bool,
        can_exec: bool,
    },
    ConnectFailed {
        name: String,
        message: Message,
    },
    Question {
        request_id: RequestId,
        question: Question,
    },
    TestQuestion {
        test_id: u64,
        request_id: RequestId,
        question: Question,
    },
    TestFinished {
        test_id: u64,
        outcome: TestOutcome,
    },
    Disconnected {
        session: SessionId,
        name: String,
    },
    SessionHealth {
        session: SessionId,
        healthy: bool,
    },
    ConnectionState {
        name: String,
        state: ConnectionState,
    },
    ShellReady {
        session: SessionId,
        invocation: ShellInvocation,
    },
    LocalShellReady {
        invocation: ShellInvocation,
    },
    TerminalOpened {
        id: TerminalId,
        session: SessionId,
        stream: Handover<ShellStream>,
    },
    TerminalOpenFailed {
        id: TerminalId,
        message: Message,
    },
    Listed {
        location: Location,
        path: VfsPath,
        entries: Vec<Entry>,
    },
    Revealed {
        location: Location,
        folder: VfsPath,
        name: String,
    },
    PathOpened {
        location: Location,
    },
    PathRejected {
        location: Location,
    },
    PathCompleted {
        location: Location,
        text: String,
        completion: Completion,
    },
    FreeSpace {
        location: Location,
        path: VfsPath,
        bytes: Option<u64>,
    },
    LocationChanged {
        location: Location,
    },
    Profiles(Vec<ConnectionEntry>),
    LastUsed(BTreeMap<String, DateTime<Utc>>),
    ProfileSaved,
    RedactionChanged(crate::config::RedactionSettings),
    ProfileRejected {
        field: Option<&'static str>,
        message: String,
    },
    Bookmarks(Vec<Bookmark>),
    TransfersChanged(TransferSnapshot),
    ConflictsFound {
        batch_id: u64,
        files: Vec<ConflictInfo>,
    },
    ConflictsWithdrawn {
        batch_ids: Vec<u64>,
    },
    SearchFound {
        request_id: RequestId,
        entry: Entry,
    },
    SearchDone {
        request_id: RequestId,
        truncated: bool,
        unreadable: usize,
    },
    SearchFailed {
        request_id: RequestId,
        message: Message,
    },
    KeyringStatus {
        available: bool,
    },
    AuditVerified(AuditStatus),
    AuditRead {
        records: Vec<AuditRecord>,
        status: AuditStatus,
    },
    KeyringWaiting {
        waiting: bool,
    },
    SaveChoice {
        save: bool,
    },
    History(Vec<HistoryEntry>),
    EditReady {
        edit_id: u64,
        file: PathBuf,
        editor: EditorCommand,
    },
    EditQuestion {
        edit_id: u64,
        name: String,
        kind: EditQuestionKind,
    },
    EditDiff {
        edit_id: u64,
        result: Result<Arc<DiffOutcome>, Message>,
    },
    EditsBusy(bool),
    ContentsCounted {
        request_id: RequestId,
        contents: Contents,
    },
    MeasureProgress {
        request_id: RequestId,
        measured: Measured,
    },
    Measured {
        request_id: RequestId,
        result: Result<Measured, Message>,
    },
    ChecksumProgress {
        request_id: RequestId,
        path: VfsPath,
        bytes_done: u64,
        bytes_total: u64,
    },
    Checksummed {
        request_id: RequestId,
        path: VfsPath,
        result: Result<Digest, Message>,
    },
    PreviewReady {
        request_id: RequestId,
        name: String,
        result: Result<Arc<Preview>, Message>,
    },
    SyncPlanReady(Arc<SyncPlan>),
    SyncWithdrawn {
        sync_ids: Vec<u64>,
    },
    ImportPlanReady(Arc<ImportPlan>),
    ImportReadFailed {
        import_id: u64,
        message: Message,
    },
    ImportDone {
        import_id: u64,
        added: usize,
        skipped: usize,
    },
    Update(UpdateState),
    Keys(Vec<LocalKey>),
    KeyGenerated {
        name: String,
        fingerprint: String,
    },
    KeyImported {
        name: String,
        fingerprint: String,
    },
    KeyFailed(Message),
    AuthorizedKeys {
        connection: String,
        outcome: Result<Vec<AuthorizedEntry>, Message>,
    },
    KeyInstalled {
        connection: String,
        fingerprint: String,
        added: bool,
    },
    Snippets(Vec<Snippet>),
    SnippetRan {
        run: RunId,
        connection: String,
        outcome: SnippetOutcome,
    },
    ToolFinished {
        call: RunId,
        outcome: Result<ToolReply, Message>,
    },
    Tools(Vec<ToolListing>),
    Agent {
        agent: AgentId,
        event: AgentEvent,
    },
    Conversations {
        connection: String,
        list: Vec<ConversationInfo>,
    },
    ConversationOpened {
        agent: AgentId,
        connection: String,
        steps: Vec<SavedStep>,
    },
    ConversationDeleted {
        agent: AgentId,
    },
    AgentContextDropped {
        agent: AgentId,
    },
    AgentRefused {
        agent: AgentId,
        message: Message,
        needs_settings: bool,
    },
    AgentFailed {
        agent: AgentId,
        message: Message,
    },
    AgentInputRedacted {
        agent: AgentId,
        count: usize,
    },
    AgentApproval {
        agent: AgentId,
        card: Option<ApprovalCard>,
        waiting: usize,
    },
    AgentApprovalExpired {
        agent: AgentId,
    },
    Providers(Vec<ProviderStatus>),
    Models {
        provider: ProviderId,
        request: RequestId,
        outcome: Result<Vec<ModelInfo>, Message>,
        needs_key: bool,
    },
    ProviderKeySaved {
        provider: ProviderId,
        session_only: bool,
    },
    ChatGptSignInStarted {
        url: SignInUrl,
    },
    CopilotNeedsDownload {
        bytes: u64,
    },
    CopilotDownload {
        done: u64,
        total: u64,
    },
    CopilotSignInStarted {
        code: SignInUrl,
        url: SignInUrl,
    },
    CopilotSignInEnded {
        error: Option<Message>,
    },
    ChatGptSignInEnded {
        error: Option<Message>,
    },
    /// An event from a feature, for the desktop half of the same feature.
    Feature(porthmos_kernel::Envelope),
    Tunnels(Vec<TunnelInfo>),
    TunnelStatus {
        key: TunnelKey,
        status: TunnelStatus,
    },
    TunnelStats(Vec<(TunnelKey, StatsSnapshot)>),
    Monitor {
        session: SessionId,
        state: MonitorState,
    },
    ProcessEnded {
        session: SessionId,
        pid: u32,
    },
    Ports {
        session: SessionId,
        state: PortsState,
    },
    Connectivity {
        session: SessionId,
        check: porthmos_monitor::Check,
        outcome: porthmos_monitor::CheckOutcome,
    },
    Services {
        session: SessionId,
        state: ServicesState,
    },
    Log {
        id: LogId,
        state: LogState,
    },
    ServiceStatus {
        session: SessionId,
        unit: String,
        text: String,
    },
    Containers {
        session: SessionId,
        state: ContainersState,
    },
    ContainerDetails {
        session: SessionId,
        container: ContainerRef,
        details: Result<Box<ContainerDetails>, Message>,
    },
    Docker {
        session: SessionId,
        kind: ResourceKind,
        list: Result<Box<ResourceList>, Message>,
    },
    ContainerStats {
        session: SessionId,
        stats: Vec<porthmos_monitor::ContainerStat>,
    },
    ContainerFilesOpened {
        session: SessionId,
    },
    DockerDetails {
        session: SessionId,
        kind: ResourceKind,
        reference: ResourceRef,
        details: Details,
    },
}

impl porthmos_kernel::Notice for Event {
    fn notice(severity: Severity, message: Message) -> Self {
        Event::Notice { severity, message }
    }
}

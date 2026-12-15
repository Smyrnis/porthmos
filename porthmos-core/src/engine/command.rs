use std::path::PathBuf;

use porthmos_keys::KeyKind;
use porthmos_monitor::{ContainerRef, ContainerVerb};
use porthmos_monitor::{ResourceKind, ResourceRef, ResourceVerb};
use porthmos_tunnel::{TunnelKey, TunnelSpec};

use porthmos_vfs::{Answer, Entry, ShellSize, VfsPath};

use crate::{
    config::{
        settings::{PanelSettings, ReopenMode},
        snippets::Snippet,
    },
    edit::{EditChoice, EditorExit},
    import::ImportSource,
    panel_memory::PanelKind,
    preview::PreviewSlot,
    profiles::ProfileDraft,
    sync::{SyncAction, SyncOptions},
    transfer::{conflicts::Resolution, rows::RowKind},
};

pub use porthmos_kernel::SessionId;
pub type TerminalId = u64;
pub type RequestId = u64;
pub type LogId = u64;
pub type RunId = u64;
pub type AgentId = u64;
pub type CardId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAnswer {
    Decline,
    Allow,
    Remember,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CardText(std::sync::Arc<str>);

impl CardText {
    pub fn new(text: &str) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for CardText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "CardText({} bytes)", self.0.len())
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Passphrase(zeroize::Zeroizing<String>);

impl Passphrase {
    pub fn new(text: String) -> Self {
        Self(zeroize::Zeroizing::new(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Passphrase(<redacted>)")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProviderKey(zeroize::Zeroizing<String>);

impl ProviderKey {
    pub fn new(text: String) -> Self {
        Self(zeroize::Zeroizing::new(text))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for ProviderKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ProviderKey(<redacted>)")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SignInUrl(String);

impl SignInUrl {
    pub fn new(url: String) -> Self {
        Self(url)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SignInUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SignInUrl(<redacted>)")
    }
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct ToolArguments(String);

impl ToolArguments {
    pub fn new(text: String) -> Self {
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ToolArguments {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ToolArguments(<redacted>)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolActor {
    User,
    Agent(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    Local,
    Session(SessionId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Connect {
        profile: String,
    },
    ReopenConnections,
    ActiveConnection {
        session: Option<SessionId>,
    },
    SetReopenMode {
        mode: ReopenMode,
    },
    SetReconnect {
        enabled: bool,
    },
    Disconnect {
        session: SessionId,
    },
    TestConnection {
        test_id: u64,
        original: Option<String>,
        draft: Box<ProfileDraft>,
    },
    CancelTest,
    Answer {
        request_id: RequestId,
        answer: Option<Answer>,
        save: bool,
    },
    PrepareShell {
        session: SessionId,
        directory: Option<VfsPath>,
    },
    PrepareLocalShell {
        directory: VfsPath,
    },
    OpenTerminal {
        id: TerminalId,
        session: SessionId,
        size: ShellSize,
    },
    OpenContainerShell {
        id: TerminalId,
        session: SessionId,
        container: ContainerRef,
        size: ShellSize,
    },
    RememberPanel {
        kind: PanelKind,
        settings: PanelSettings,
    },
    RememberTwoPanes {
        shown: bool,
    },
    RememberOpenGroups {
        groups: Vec<String>,
    },
    List {
        location: Location,
        path: Option<VfsPath>,
    },
    Reveal {
        location: Location,
        path: VfsPath,
    },
    Navigate {
        location: Location,
        from: VfsPath,
        to: VfsPath,
    },
    GoToPath {
        location: Location,
        from: VfsPath,
        text: String,
    },
    CompletePath {
        location: Location,
        from: VfsPath,
        text: String,
    },
    CreateDir {
        location: Location,
        path: VfsPath,
    },
    Rename {
        location: Location,
        from: VfsPath,
        to: VfsPath,
    },
    Delete {
        location: Location,
        paths: Vec<VfsPath>,
    },
    SetPermissions {
        location: Location,
        paths: Vec<VfsPath>,
        mode: u32,
        recursive: bool,
    },
    CountContents {
        request_id: RequestId,
        location: Location,
        folders: Vec<VfsPath>,
    },
    CancelCount,
    Measure {
        request_id: RequestId,
        location: Location,
        paths: Vec<VfsPath>,
    },
    Checksum {
        request_id: RequestId,
        location: Location,
        paths: Vec<VfsPath>,
    },
    CancelProperties {
        request_id: RequestId,
    },
    Copy {
        from: Location,
        entries: Vec<Entry>,
        to: Location,
        dest_dir: VfsPath,
    },
    Move {
        from: Location,
        entries: Vec<Entry>,
        to: Location,
        dest_dir: VfsPath,
    },
    ResolveConflicts {
        batch_id: u64,
        answers: Option<Vec<Resolution>>,
    },
    CancelAllTransfers,
    SetSpeedLimit {
        bytes_per_second: Option<u64>,
    },
    CancelRow {
        kind: RowKind,
    },
    PauseRow {
        kind: RowKind,
    },
    ResumeRow {
        kind: RowKind,
    },
    ReorderRow {
        kind: RowKind,
        earlier: bool,
    },
    RetryRow {
        kind: RowKind,
    },
    ClearFinished,
    Search {
        request_id: RequestId,
        location: Location,
        root: VfsPath,
        pattern: String,
    },
    CancelSearch,
    ListProfiles,
    VerifyAudit,
    ReadAudit,
    SetAgentPolicies {
        policies: crate::AgentPolicies,
    },
    SetRedaction {
        redaction: crate::config::RedactionSettings,
    },
    SetCommandRules {
        rules: porthmos_broker::CommandRules,
    },
    SaveProfile {
        original: Option<String>,
        draft: Box<ProfileDraft>,
    },
    DeleteProfile {
        name: String,
    },
    SaveSshLabels {
        name: String,
        group: String,
        tags: String,
        environment: String,
        local_model_only: bool,
        color: String,
        policy: String,
    },
    MoveSshLabels {
        from: String,
        to: String,
    },
    ForgetSshLabels {
        name: String,
    },
    RememberSaveChoice {
        save: bool,
    },
    ForgetSshPassword {
        alias: String,
    },
    AddBookmark {
        label: String,
        location: Location,
        path: VfsPath,
    },
    RemoveBookmark {
        index: usize,
    },
    ListHistory,
    ClearHistory,
    EditFile {
        location: Location,
        path: VfsPath,
    },
    Preview {
        request_id: RequestId,
        location: Location,
        path: VfsPath,
    },
    PreviewHint {
        request_id: RequestId,
        location: Location,
        path: VfsPath,
    },
    CancelPreview {
        slot: PreviewSlot,
    },
    FinishEdit {
        edit_id: u64,
        exit: EditorExit,
    },
    ResolveEdit {
        edit_id: u64,
        choice: EditChoice,
    },
    ShowEditDiff {
        edit_id: u64,
    },
    StartSync {
        session: SessionId,
        local_dir: VfsPath,
        remote_dir: VfsPath,
        options: SyncOptions,
    },
    RunSync {
        sync_id: u64,
        choices: Vec<(u32, SyncAction)>,
    },
    CancelSync {
        sync_id: u64,
    },
    ReadImport {
        import_id: u64,
        source: ImportSource,
        path: PathBuf,
    },
    RunImport {
        import_id: u64,
        rows: Vec<u32>,
    },
    CancelImport {
        import_id: u64,
    },
    CheckForUpdate {
        manual: bool,
    },
    ListKeys,
    GenerateKey {
        kind: KeyKind,
        name: String,
        comment: String,
        passphrase: Passphrase,
    },
    ImportKey {
        path: PathBuf,
        name: String,
        passphrase: Passphrase,
    },
    SetConnectionIdentity {
        connection: String,
        path: Option<String>,
    },
    InstallKey {
        connection: String,
        public_line: String,
    },
    ListAuthorizedKeys {
        connection: String,
    },
    RemoveAuthorizedKey {
        connection: String,
        fingerprint: String,
    },
    SaveSnippet {
        original: Option<String>,
        snippet: Box<Snippet>,
    },
    DeleteSnippet {
        name: String,
    },
    ImportSnippets {
        path: PathBuf,
    },
    ExportSnippets {
        path: PathBuf,
    },
    RunSnippet {
        run: RunId,
        command: String,
        connections: Vec<String>,
    },
    CancelSnippetRun {
        run: RunId,
        connection: Option<String>,
    },
    RunTool {
        call: RunId,
        actor: ToolActor,
        connection: String,
        tool: String,
        arguments: ToolArguments,
    },
    CancelTool {
        call: RunId,
    },
    ListTools {
        actor: ToolActor,
    },
    AgentSend {
        agent: AgentId,
        session: SessionId,
        text: String,
        mode: porthmos_broker::Mode,
        // The provider and model picked for this chat; None uses the default from Settings.
        model: Option<(porthmos_provider::ProviderId, String)>,
    },
    AgentCancel {
        agent: AgentId,
    },
    AgentReset {
        agent: AgentId,
    },
    ListConversations {
        connection: String,
    },
    OpenConversation {
        agent: AgentId,
        session: SessionId,
        id: String,
    },
    DeleteConversation {
        connection: String,
        id: String,
    },
    RenameConversation {
        connection: String,
        id: String,
        title: String,
    },
    AgentDecide {
        agent: AgentId,
        card: CardId,
        answer: CardAnswer,
        reason: Option<String>,
        sudo_password: Option<Passphrase>,
    },
    SetProviderKey {
        provider: porthmos_provider::ProviderId,
        key: ProviderKey,
    },
    ListProviders,
    ListModels {
        provider: porthmos_provider::ProviderId,
        request: RequestId,
    },
    ChatGptSignIn,
    ChatGptSignOut,
    CopilotSignIn {
        /// The owner has agreed to download the runtime.
        download_confirmed: bool,
    },
    CopilotCancel,
    CopilotSignOut {
        remove_runtime: bool,
    },
    SetAgentSettings {
        provider: porthmos_provider::ProviderId,
        model: String,
    },
    SetEndpoint {
        provider: porthmos_provider::ProviderId,
        address: String,
        runs_here: bool,
        context_window: u64,
    },
    RemoveProvider {
        provider: porthmos_provider::ProviderId,
    },
    /// A message for one feature; the engine hands it to the feature the envelope names.
    Feature(porthmos_kernel::Envelope),
    SaveTunnel {
        original: Option<TunnelKey>,
        spec: Box<TunnelSpec>,
    },
    DeleteTunnel {
        key: TunnelKey,
    },
    StartTunnel {
        key: TunnelKey,
    },
    StopTunnel {
        key: TunnelKey,
    },
    RestartTunnel {
        key: TunnelKey,
    },
    StartMonitor {
        session: SessionId,
    },
    RefreshMonitor {
        session: SessionId,
        pair: bool,
    },
    StopMonitor {
        session: SessionId,
    },
    StartPorts {
        session: SessionId,
    },
    RefreshPorts {
        session: SessionId,
    },
    StopPorts {
        session: SessionId,
    },
    CheckConnectivity {
        session: SessionId,
        check: porthmos_monitor::Check,
    },
    StartServices {
        session: SessionId,
    },
    RefreshServices {
        session: SessionId,
    },
    StopServices {
        session: SessionId,
    },
    StartContainers {
        session: SessionId,
    },
    RefreshContainers {
        session: SessionId,
    },
    StopContainers {
        session: SessionId,
    },
    ContainerAction {
        session: SessionId,
        container: ContainerRef,
        verb: ContainerVerb,
    },
    ContainerDetails {
        session: SessionId,
        container: ContainerRef,
    },
    ContainerStats {
        session: SessionId,
    },
    OpenContainerFiles {
        session: SessionId,
        container: ContainerRef,
    },
    ListDocker {
        session: SessionId,
        kind: ResourceKind,
    },
    DockerAction {
        session: SessionId,
        kind: ResourceKind,
        reference: ResourceRef,
        verb: ResourceVerb,
    },
    DockerTask {
        session: SessionId,
        task: porthmos_monitor::DockerTask,
    },
    DockerDetails {
        session: SessionId,
        kind: ResourceKind,
        reference: ResourceRef,
    },
    StartLog {
        id: LogId,
        session: SessionId,
        source: porthmos_monitor::LogSource,
        initial_lines: u32,
    },
    StopLog {
        id: LogId,
    },
    ServiceAction {
        session: SessionId,
        unit: String,
        verb: porthmos_monitor::ServiceVerb,
    },
    ServiceStatus {
        session: SessionId,
        unit: String,
    },
    SignalProcess {
        session: SessionId,
        pid: u32,
        name: String,
        signal: crate::ProcessSignal,
    },
    ReniceProcess {
        session: SessionId,
        pid: u32,
        name: String,
        nice: crate::Nice,
    },
    Shutdown,
}

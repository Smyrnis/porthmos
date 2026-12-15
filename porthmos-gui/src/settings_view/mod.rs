use std::collections::HashMap;

use porthmos_core::config::ProviderSettings;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::theme::ThemeBase;
use porthmos_core::{AgentPolicies, CommandRules, RedactionSettings};
use porthmos_core::{LogsSettings, ModelInfo, ProviderId, ProviderKind, RefreshSettings, ReopenMode, UpdateMode};

use crate::dialogs::Typed;
use porthmos_core::theme::Rgb;

use crate::geometry::ROW_HEIGHT;
use crate::shortcuts::{Action, Platform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleList {
    Allow,
    Deny,
    PolicyAllow,
    PolicyDeny,
    NeverSend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiSettings {
    pub editor: Option<String>,
    pub terminal: Option<String>,
    pub embedded_terminal: bool,
    pub auto_upload: bool,
    pub compare_limit_mib: u64,
    pub update_mode: UpdateMode,
    pub search_preview: bool,
    pub search_max_depth: usize,
    pub search_max_results: usize,
    pub reopen: ReopenMode,
    pub reconnect: bool,
    pub lock: porthmos_core::LockSettings,
    pub refresh: RefreshSettings,
    pub logs: LogsSettings,
    pub theme_base: ThemeBase,
    pub accent: Option<Rgb>,
    pub text_size: u8,
    pub row_density: RowDensity,
    pub date_format: DateFormat,
    pub start_folder: StartFolder,
    pub terminal_font: Option<String>,
    pub code_font: Option<String>,
    pub language: Option<String>,
    pub agent_provider: ProviderId,
    pub agent_model: String,
    pub command_rules: CommandRules,
    pub redaction: RedactionSettings,
    pub policies: AgentPolicies,
    pub providers: ProviderSettings,
}

impl Default for GuiSettings {
    fn default() -> Self {
        Self {
            editor: None,
            terminal: None,
            embedded_terminal: true,
            auto_upload: true,
            compare_limit_mib: porthmos_core::config::settings::DEFAULT_COMPARE_LIMIT_MIB,
            update_mode: UpdateMode::Auto,
            search_preview: false,
            search_max_depth: porthmos_core::config::settings::DEFAULT_SEARCH_DEPTH,
            search_max_results: porthmos_core::config::settings::DEFAULT_SEARCH_RESULTS,
            reopen: ReopenMode::Off,
            reconnect: false,
            lock: porthmos_core::LockSettings::default(),
            refresh: RefreshSettings::default(),
            logs: LogsSettings::default(),
            theme_base: ThemeBase::System,
            accent: None,
            text_size: DEFAULT_TEXT_SIZE,
            row_density: RowDensity::Regular,
            date_format: DateFormat::Iso,
            start_folder: StartFolder::Last,
            terminal_font: None,
            code_font: None,
            language: None,
            agent_provider: ProviderKind::Anthropic.into(),
            agent_model: String::new(),
            command_rules: CommandRules::default(),
            redaction: RedactionSettings::default(),
            policies: AgentPolicies::new(),
            providers: ProviderSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Language,
    Shortcuts,
    Appearance,
    Editing,
    Terminal,
    Search,
    Startup,
    Connections,
    Updates,
    Refresh,
    Logs,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogsField {
    MaxLines,
    InitialLines,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AgentPage {
    #[default]
    Model,
    Rules,
    Policies,
    Privacy,
}

impl AgentPage {
    pub const ALL: [AgentPage; 4] = [AgentPage::Model, AgentPage::Rules, AgentPage::Policies, AgentPage::Privacy];

    pub fn title(self) -> String {
        match self {
            AgentPage::Model => tr("Model"),
            AgentPage::Rules => tr("Rules"),
            AgentPage::Policies => tr("Policies"),
            AgentPage::Privacy => tr("Privacy"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsCategory {
    #[default]
    General,
    Appearance,
    Files,
    Terminal,
    Connections,
    Shortcuts,
    Agent,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 7] = [
        SettingsCategory::General,
        SettingsCategory::Appearance,
        SettingsCategory::Files,
        SettingsCategory::Terminal,
        SettingsCategory::Connections,
        SettingsCategory::Shortcuts,
        SettingsCategory::Agent,
    ];

    pub fn title(self) -> String {
        match self {
            SettingsCategory::General => tr("General"),
            SettingsCategory::Appearance => tr("Appearance"),
            SettingsCategory::Files => tr("Files and editing"),
            SettingsCategory::Terminal => tr("Terminal"),
            SettingsCategory::Connections => tr("Connections"),
            SettingsCategory::Shortcuts => tr("Shortcuts"),
            SettingsCategory::Agent => tr("Agent"),
        }
    }

    pub fn sections(self) -> &'static [SettingsSection] {
        match self {
            SettingsCategory::General => &[
                SettingsSection::Language,
                SettingsSection::Startup,
                SettingsSection::Updates,
                SettingsSection::Refresh,
                SettingsSection::Logs,
            ],
            SettingsCategory::Appearance => &[SettingsSection::Appearance],
            SettingsCategory::Files => &[SettingsSection::Editing, SettingsSection::Search],
            SettingsCategory::Terminal => &[SettingsSection::Terminal],
            SettingsCategory::Connections => &[SettingsSection::Connections],
            SettingsCategory::Shortcuts => &[SettingsSection::Shortcuts],
            SettingsCategory::Agent => &[SettingsSection::Agent],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedField {
    Editor,
    CompareLimit,
    SearchDepth,
    TextSize,
    SearchResults,
    Terminal,
    StartFolder,
    Font(FontRole),
    Refresh(porthmos_core::RefreshTab),
    Logs(LogsField),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsMessage {
    Error(String),
    Note(String),
}

#[derive(Debug)]
pub struct SettingsState {
    pub category: SettingsCategory,
    pub search: String,
    pub keys_for: Platform,
    pub capturing: Option<Action>,
    pub unsaved: Option<TypedField>,
    pub editor_text: String,
    pub compare_limit_text: String,
    pub search_depth_text: String,
    pub text_size_text: String,
    pub search_results_text: String,
    pub terminal_text: String,
    pub start_folder_text: String,
    pub terminal_font_text: String,
    pub code_font_text: String,
    pub refresh_text: [String; 3],
    pub logs_max_text: String,
    pub logs_initial_text: String,
    pub agent_model_text: String,
    pub allow_text: String,
    pub deny_text: String,
    pub policy_viewed: Option<String>,
    pub never_send_host: Option<String>,
    pub never_send_text: String,
    pub policy_name_text: String,
    pub policy_allow_text: String,
    pub policy_deny_text: String,
    pub agent_page: AgentPage,
    pub agent_viewed: ProviderId,
    pub agent_key: Typed,
    pub agent_has_key: HashMap<ProviderId, bool>,
    pub agent_address_text: String,
    pub agent_context_text: String,
    pub agent_server_name: String,
    pub agent_server_address: String,
    pub message: Option<SettingsMessage>,
}

impl SettingsState {
    pub fn new(settings: &GuiSettings) -> Self {
        let mut state = Self {
            category: SettingsCategory::default(),
            search: String::new(),
            keys_for: Platform::current(),
            capturing: None,
            unsaved: None,
            editor_text: settings.editor.clone().unwrap_or_default(),
            compare_limit_text: settings.compare_limit_mib.to_string(),
            search_depth_text: settings.search_max_depth.to_string(),
            text_size_text: settings.text_size.to_string(),
            search_results_text: settings.search_max_results.to_string(),
            terminal_text: settings.terminal.clone().unwrap_or_default(),
            terminal_font_text: settings.terminal_font.clone().unwrap_or_default(),
            code_font_text: settings.code_font.clone().unwrap_or_default(),
            start_folder_text: match &settings.start_folder {
                StartFolder::Fixed(path) => path.clone(),
                _ => String::new(),
            },
            refresh_text: crate::refresh::ALL
                .map(|tab| crate::refresh::setting(&settings.refresh, tab).interval_seconds.to_string()),
            logs_max_text: settings.logs.max_lines.to_string(),
            logs_initial_text: settings.logs.initial_lines.to_string(),
            agent_model_text: settings.agent_model.clone(),
            allow_text: String::new(),
            deny_text: String::new(),
            policy_viewed: None,
            never_send_host: None,
            never_send_text: String::new(),
            policy_name_text: String::new(),
            policy_allow_text: String::new(),
            policy_deny_text: String::new(),
            agent_page: AgentPage::default(),
            agent_viewed: settings.agent_provider.clone(),
            agent_key: Typed::default(),
            agent_has_key: HashMap::new(),
            agent_address_text: String::new(),
            agent_context_text: String::new(),
            agent_server_name: String::new(),
            agent_server_address: String::new(),
            message: None,
        };
        state.show_endpoint(&settings.providers);
        state
    }

    pub fn show_endpoint(&mut self, providers: &ProviderSettings) {
        let shown = providers.get(&self.agent_viewed);
        self.agent_address_text = shown.as_ref().map(|settings| settings.address.clone()).unwrap_or_default();
        self.agent_context_text = shown.map(|settings| settings.context_window.to_string()).unwrap_or_default();
    }
}

pub const COPILOT_USAGE_URL: &str = "https://github.com/settings/copilot";

pub const PROVIDERS: [ProviderKind; 4] =
    [ProviderKind::Anthropic, ProviderKind::OpenAi, ProviderKind::ChatGpt, ProviderKind::Copilot];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CopilotSignIn {
    #[default]
    Idle,
    Confirming {
        bytes: u64,
    },
    Downloading {
        done: u64,
        total: u64,
    },
    Waiting {
        /// Empty until GitHub has answered.
        code: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ChatGptSignIn {
    #[default]
    Idle,
    Waiting,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelList {
    Loading,
    Ready(Vec<ModelInfo>),
    NeedsKey,
    Failed(String),
}

pub const MIN_TEXT_SIZE: u8 = 9;
pub const MAX_TEXT_SIZE: u8 = 32;
pub const DEFAULT_TEXT_SIZE: u8 = 13;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RowDensity {
    Compact,
    #[default]
    Regular,
    Roomy,
}

impl RowDensity {
    pub const ALL: [RowDensity; 3] = [RowDensity::Compact, RowDensity::Regular, RowDensity::Roomy];

    pub fn name(self) -> &'static str {
        match self {
            RowDensity::Compact => "compact",
            RowDensity::Regular => "regular",
            RowDensity::Roomy => "roomy",
        }
    }

    pub fn title(self) -> String {
        match self {
            RowDensity::Compact => tr("Compact"),
            RowDensity::Regular => tr("Regular"),
            RowDensity::Roomy => tr("Roomy"),
        }
    }

    pub fn row_height(self) -> f32 {
        match self {
            RowDensity::Compact => ROW_HEIGHT - 4.0,
            RowDensity::Regular => ROW_HEIGHT,
            RowDensity::Roomy => ROW_HEIGHT + 4.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StartFolder {
    #[default]
    Last,
    Home,
    Fixed(String),
}

impl StartFolder {
    /// The `[gui] start_folder` value; `None` (the default) removes the key.
    pub fn stored(&self) -> Option<String> {
        match self {
            StartFolder::Last => None,
            StartFolder::Home => Some("home".to_string()),
            StartFolder::Fixed(path) => Some(path.clone()),
        }
    }
}

/// A fixed folder must be an absolute path to an existing folder; blank means "use the choice above".
pub fn start_folder_from_text(text: &str) -> Option<StartFolder> {
    let text = text.trim();
    if text.is_empty() {
        return Some(StartFolder::Last);
    }
    let path = std::path::Path::new(text);
    (path.is_absolute() && path.is_dir()).then(|| StartFolder::Fixed(text.to_string()))
}

pub fn start_folder_from_frontend(frontend: &toml::Table) -> (StartFolder, Option<String>) {
    let Some(value) = frontend.get("gui").and_then(toml::Value::as_table).and_then(|gui| gui.get("start_folder"))
    else {
        return (StartFolder::Last, None);
    };
    match value.as_str() {
        Some("last") => (StartFolder::Last, None),
        Some("home") => (StartFolder::Home, None),
        Some(path) if std::path::Path::new(path).is_absolute() => (StartFolder::Fixed(path.to_string()), None),
        _ => {
            (StartFolder::Last, Some("gui start_folder must be last, home or an absolute path; using last".to_string()))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    Terminal,
    Code,
}

impl FontRole {
    pub fn key(self) -> &'static str {
        match self {
            FontRole::Terminal => "terminal_font",
            FontRole::Code => "code_font",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontProblem {
    NotInstalled,
    NotMonospaced,
}

const BUNDLED_MONO: &str = "IBM Plex Mono";

/// Why `name` cannot be used as a terminal or code font, given every installed face as
/// (family names, is monospaced). The bundled font always works.
pub fn font_problem(name: &str, faces: &[(Vec<String>, bool)]) -> Option<FontProblem> {
    if name.eq_ignore_ascii_case(BUNDLED_MONO) {
        return None;
    }
    let mut found =
        faces.iter().filter(|(families, _)| families.iter().any(|family| family.eq_ignore_ascii_case(name)));
    match found.next() {
        None => Some(FontProblem::NotInstalled),
        Some(_)
            if faces.iter().any(|(families, mono)| *mono && families.iter().any(|f| f.eq_ignore_ascii_case(name))) =>
        {
            None
        }
        Some(_) => Some(FontProblem::NotMonospaced),
    }
}

/// Checks `name` against the fonts installed on this computer.
pub fn check_font(name: &str) -> Option<FontProblem> {
    if name.eq_ignore_ascii_case(BUNDLED_MONO) {
        return None;
    }
    let mut system = iced::advanced::graphics::text::font_system().write().ok()?;
    let faces: Vec<(Vec<String>, bool)> = system
        .raw()
        .db()
        .faces()
        .map(|face| (face.families.iter().map(|(family, _)| family.clone()).collect(), face.monospaced))
        .collect();
    font_problem(name, &faces)
}

/// The fonts named in the `[gui]` table that this computer can use, with a warning for each that it cannot.
pub fn fonts_from_frontend(frontend: &toml::Table) -> (Option<String>, Option<String>, Vec<String>) {
    let gui = frontend.get("gui").and_then(toml::Value::as_table);
    let mut warnings = Vec::new();
    let mut pick = |role: FontRole| {
        let name = gui.and_then(|gui| gui.get(role.key())).and_then(toml::Value::as_str)?.trim();
        if name.is_empty() {
            return None;
        }
        match check_font(name) {
            None => Some(name.to_string()),
            Some(_) => {
                warnings.push(format!(
                    "gui {} \"{name}\" is not an installed monospaced font; using the default",
                    role.key()
                ));
                None
            }
        }
    };
    let (terminal, code) = (pick(FontRole::Terminal), pick(FontRole::Code));
    (terminal, code, warnings)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DateFormat {
    #[default]
    Iso,
    Local,
    Relative,
}

impl DateFormat {
    pub const ALL: [DateFormat; 3] = [DateFormat::Iso, DateFormat::Local, DateFormat::Relative];

    pub fn name(self) -> &'static str {
        match self {
            DateFormat::Iso => "iso",
            DateFormat::Local => "local",
            DateFormat::Relative => "relative",
        }
    }

    pub fn title(self) -> String {
        match self {
            DateFormat::Iso => tr("ISO date"),
            DateFormat::Local => tr("Follow the language"),
            DateFormat::Relative => tr("Relative"),
        }
    }
}

pub fn date_format_from_frontend(frontend: &toml::Table) -> (DateFormat, Option<String>) {
    let Some(value) = frontend.get("gui").and_then(toml::Value::as_table).and_then(|gui| gui.get("date_format")) else {
        return (DateFormat::default(), None);
    };
    match DateFormat::ALL.into_iter().find(|known| value.as_str() == Some(known.name())) {
        Some(known) => (known, None),
        None => (DateFormat::default(), Some("gui date_format must be iso, local or relative; using iso".to_string())),
    }
}

fn text_size_in_range(size: u8) -> bool {
    (MIN_TEXT_SIZE..=MAX_TEXT_SIZE).contains(&size)
}

pub fn text_size_from_text(text: &str) -> Option<u8> {
    text.trim().parse::<u8>().ok().filter(|size| text_size_in_range(*size))
}

pub fn interface_from_frontend(frontend: &toml::Table) -> (u8, RowDensity, Vec<String>) {
    let gui = frontend.get("gui").and_then(toml::Value::as_table);
    let mut warnings = Vec::new();
    let mut text_size = DEFAULT_TEXT_SIZE;
    let mut density = RowDensity::default();
    if let Some(value) = gui.and_then(|gui| gui.get("text_size")) {
        match value.as_integer().and_then(|size| u8::try_from(size).ok()).filter(|size| text_size_in_range(*size)) {
            Some(size) => text_size = size,
            None => warnings.push("gui text_size must be a whole number from 9 to 32; using 13".to_string()),
        }
    }
    if let Some(value) = gui.and_then(|gui| gui.get("row_density")) {
        match RowDensity::ALL.into_iter().find(|known| value.as_str() == Some(known.name())) {
            Some(known) => density = known,
            None => warnings.push("gui row_density must be compact, regular or roomy; using regular".to_string()),
        }
    }
    (text_size, density, warnings)
}

pub fn setting_matches(query: &str, texts: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || texts.iter().any(|text| text.to_lowercase().contains(&query))
}

pub fn compare_limit_from_text(text: &str) -> Option<u64> {
    use porthmos_core::config::settings::{MAX_COMPARE_LIMIT_MIB, MIN_COMPARE_LIMIT_MIB};
    text.trim().parse::<u64>().ok().filter(|mib| (MIN_COMPARE_LIMIT_MIB..=MAX_COMPARE_LIMIT_MIB).contains(mib))
}

pub fn refresh_seconds_from_text(text: &str) -> Option<u64> {
    use porthmos_core::config::settings::{MAX_REFRESH_SECONDS, MIN_REFRESH_SECONDS};
    text.trim().parse::<u64>().ok().filter(|seconds| (MIN_REFRESH_SECONDS..=MAX_REFRESH_SECONDS).contains(seconds))
}

pub fn logs_max_lines_from_text(text: &str) -> Option<u32> {
    use porthmos_core::config::settings::LOGS_MAX_LINES_RANGE;
    text.trim().parse::<u32>().ok().filter(|lines| LOGS_MAX_LINES_RANGE.contains(lines))
}

pub fn logs_initial_lines_from_text(text: &str) -> Option<u32> {
    use porthmos_core::config::settings::LOGS_INITIAL_LINES_RANGE;
    text.trim().parse::<u32>().ok().filter(|lines| LOGS_INITIAL_LINES_RANGE.contains(lines))
}

pub fn logs_bounds(field: LogsField) -> (u32, u32) {
    use porthmos_core::config::settings::{LOGS_INITIAL_LINES_RANGE, LOGS_MAX_LINES_RANGE};
    let range = match field {
        LogsField::MaxLines => LOGS_MAX_LINES_RANGE,
        LogsField::InitialLines => LOGS_INITIAL_LINES_RANGE,
    };
    (*range.start(), *range.end())
}

pub fn logs_range_text(field: LogsField) -> String {
    let (min, max) = logs_bounds(field);
    i18n::text_with("gui.settings.logs_range", &[("min", &min.to_string()), ("max", &max.to_string())])
}

pub fn search_depth_from_text(text: &str) -> Option<usize> {
    use porthmos_core::config::settings::{MAX_SEARCH_DEPTH, MIN_SEARCH_DEPTH};
    text.trim().parse::<usize>().ok().filter(|depth| (MIN_SEARCH_DEPTH..=MAX_SEARCH_DEPTH).contains(depth))
}

pub fn search_results_from_text(text: &str) -> Option<usize> {
    use porthmos_core::config::settings::{MAX_SEARCH_RESULTS, MIN_SEARCH_RESULTS};
    text.trim().parse::<usize>().ok().filter(|count| (MIN_SEARCH_RESULTS..=MAX_SEARCH_RESULTS).contains(count))
}

pub fn editor_from_text(text: &str) -> Option<String> {
    Some(text.trim()).filter(|editor| !editor.is_empty()).map(str::to_string)
}

impl SettingsState {
    pub fn rule_text(&self, list: RuleList) -> &str {
        match list {
            RuleList::Allow => &self.allow_text,
            RuleList::Deny => &self.deny_text,
            RuleList::PolicyAllow => &self.policy_allow_text,
            RuleList::PolicyDeny => &self.policy_deny_text,
            RuleList::NeverSend => &self.never_send_text,
        }
    }

    pub fn rule_text_mut(&mut self, list: RuleList) -> &mut String {
        match list {
            RuleList::Allow => &mut self.allow_text,
            RuleList::Deny => &mut self.deny_text,
            RuleList::PolicyAllow => &mut self.policy_allow_text,
            RuleList::PolicyDeny => &mut self.policy_deny_text,
            RuleList::NeverSend => &mut self.never_send_text,
        }
    }
}

#[cfg(test)]
mod tests;

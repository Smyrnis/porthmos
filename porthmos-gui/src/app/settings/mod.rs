use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use std::path::PathBuf;

use iced::Task;
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::Id;
use iced::widget::operation::{self, RelativeOffset};
use porthmos_core::config::{
    DEFAULT_CONTEXT_WINDOW, EndpointSettings, MAX_CONTEXT_WINDOW, MIN_CONTEXT_WINDOW, address_problem, is_this_computer,
};
use porthmos_core::theme::{self, ThemeBase};
use porthmos_core::{
    Command, ProviderId, ProviderKey, ProviderKind, ProviderStatus, RedactionSettings, ReopenMode, Severity, UpdateMode,
};

use super::{App, Message};
use crate::dialogs::Typed;
use crate::refresh;
use crate::settings_view::{
    COPILOT_USAGE_URL, ChatGptSignIn, CopilotSignIn, FontProblem, FontRole, GuiSettings, LogsField, ModelList,
    SettingsCategory, SettingsMessage, SettingsState, StartFolder, TypedField, compare_limit_from_text,
    editor_from_text, logs_initial_lines_from_text, logs_max_lines_from_text, logs_range_text,
    refresh_seconds_from_text, search_depth_from_text, search_results_from_text, start_folder_from_text,
    text_size_from_text,
};
use crate::settings_view::{RuleList, check_font};
use crate::shortcuts::{Action, AssignError, KeyPress, chord_from_press, effective};
use crate::theme::{ThemeSettings, palette_for};
use crate::view::settings::{ChatGptState, CopilotState, KeyState};
use crate::workspace::Workspace;
use porthmos_core::config::file_edit::{self, Edit};
use porthmos_core::{AgentMode, AgentPolicies, AgentPolicy, CommandRules, policy_name};

fn font_problem_text(problem: FontProblem) -> String {
    match problem {
        FontProblem::NotInstalled => tr("That font is not installed on this computer."),
        FontProblem::NotMonospaced => tr("That font is not monospaced, so text would not line up."),
    }
}

fn start_folder_text() -> String {
    tr("Enter the full path of a folder that exists, or leave it empty.")
}

fn restart_note() -> String {
    tr("Saved. Takes effect the next time Porthmos starts.")
}
fn applied_note() -> String {
    tr("Saved.")
}
fn reserved_text() -> String {
    tr("That shortcut is reserved by the system.")
}
fn compare_limit_text() -> String {
    tr("Enter a whole number from 1 to 64.")
}
fn text_size_text() -> String {
    tr("Enter a whole number from 9 to 32.")
}
fn search_depth_text() -> String {
    tr("Enter a whole number from 1 to 64.")
}
fn search_results_text() -> String {
    tr("Enter a whole number from 10 to 10000.")
}
fn refresh_seconds_text() -> String {
    tr("Enter a whole number from 2 to 300.")
}
fn no_config_text() -> String {
    tr("The location of the configuration file is unknown.")
}

fn plain_title(action: Action) -> String {
    action.title().trim_end_matches('\u{2026}').to_string()
}

fn rules_in(rules: &mut CommandRules, list: RuleList) -> &mut Vec<String> {
    match list {
        RuleList::Allow | RuleList::PolicyAllow => &mut rules.allow,
        RuleList::Deny | RuleList::PolicyDeny | RuleList::NeverSend => &mut rules.deny,
    }
}

fn typed_field(message: &Message) -> Option<TypedField> {
    Some(match message {
        Message::SettingsEditorTyped(_) => TypedField::Editor,
        Message::SettingsCompareLimitTyped(_) => TypedField::CompareLimit,
        Message::SettingsSearchDepthTyped(_) => TypedField::SearchDepth,
        Message::SettingsTextSizeTyped(_) => TypedField::TextSize,
        Message::SettingsSearchResultsTyped(_) => TypedField::SearchResults,
        Message::SettingsTerminalTyped(_) => TypedField::Terminal,
        Message::SettingsStartTyped(_) => TypedField::StartFolder,
        Message::SettingsFontTyped(role, _) => TypedField::Font(*role),
        Message::SettingsRefreshTyped(tab, _) => TypedField::Refresh(*tab),
        Message::SettingsLogsTyped(field, _) => TypedField::Logs(*field),
        _ => return None,
    })
}

fn applied_field(message: &Message) -> Option<TypedField> {
    Some(match message {
        Message::SettingsEditorApplied => TypedField::Editor,
        Message::SettingsCompareLimitApplied => TypedField::CompareLimit,
        Message::SettingsSearchDepthApplied => TypedField::SearchDepth,
        Message::SettingsTextSizeApplied => TypedField::TextSize,
        Message::SettingsSearchResultsApplied => TypedField::SearchResults,
        Message::SettingsTerminalApplied => TypedField::Terminal,
        Message::SettingsStartApplied => TypedField::StartFolder,
        Message::SettingsFontApplied(role) => TypedField::Font(*role),
        Message::SettingsRefreshApplied(tab) => TypedField::Refresh(*tab),
        Message::SettingsLogsApplied(field) => TypedField::Logs(*field),
        _ => return None,
    })
}

impl App {
    pub fn with_settings(mut self, settings: GuiSettings, config_file: PathBuf) -> App {
        self.start_lock(settings.lock);
        self.gui_settings = settings;
        self.config_file = Some(config_file);
        self
    }

    pub fn with_theme_accent(mut self, accent: Option<theme::Rgb>) -> App {
        self.theme_accent = accent;
        self
    }

    pub fn gui_settings(&self) -> &GuiSettings {
        &self.gui_settings
    }

    pub fn settings_terminal_id() -> Id {
        Id::new("settings-terminal")
    }

    pub fn settings_editor_id() -> Id {
        Id::new("settings-editor")
    }

    pub fn settings_list_id() -> Id {
        Id::new("settings-list")
    }

    pub fn settings_state(&self) -> Option<&SettingsState> {
        self.settings_state.as_ref()
    }

    #[cfg(test)]
    pub fn settings_open(&self) -> bool {
        self.settings_state.is_some()
    }

    pub(in crate::app) fn open_settings(&mut self) -> Task<Message> {
        if self.workspace != Workspace::Settings && self.modals.is_empty() {
            self.set_workspace(Workspace::Settings);
            self.settings_state = Some(SettingsState::new(&self.gui_settings));
        }
        Task::none()
    }

    pub(in crate::app) fn close_settings(&mut self) -> Task<Message> {
        if self.workspace == Workspace::Settings {
            self.set_workspace(Workspace::Files);
        }
        Task::none()
    }

    pub(in crate::app) fn recording_shortcut(&self) -> bool {
        self.settings_state.as_ref().is_some_and(|state| state.capturing.is_some())
    }

    pub(in crate::app) fn settings_page_key(&mut self, press: &KeyPress) -> Task<Message> {
        let (key, modifiers) = effective(press);
        let closes = press.key == Key::Named(Named::Escape)
            || self.shortcuts.action_for(&key, modifiers) == Some(Action::Settings);
        if press.key == Key::Named(Named::Escape)
            && !self.recording_shortcut()
            && self.settings_state.as_ref().is_some_and(|state| !state.search.is_empty())
        {
            if let Some(state) = self.settings_state_mut() {
                state.search.clear();
            }
            return Task::none();
        }
        if press.key == Key::Named(Named::Escape)
            && !self.recording_shortcut()
            && let Some(state) = self.settings_state_mut()
        {
            state.unsaved = None;
        }
        if closes || self.recording_shortcut() { self.settings_key(press) } else { self.global_shortcut(press) }
    }

    pub(in crate::app) fn open_agent_settings(&mut self) -> Task<Message> {
        let opening = self.open_settings();
        let shown = self.settings_message(Message::SettingsCategoryChosen(SettingsCategory::Agent));
        Task::batch([opening, shown])
    }

    pub fn agent_key_state(&self, provider: &ProviderId) -> KeyState {
        match self.settings_state.as_ref().and_then(|state| state.agent_has_key.get(provider)) {
            None => KeyState::Checking,
            Some(false) => KeyState::Missing,
            Some(true) if self.agent.key_session_only.contains(provider) => KeyState::SessionOnly,
            Some(true) => KeyState::Saved,
        }
    }

    pub fn agent_tick_available(&self) -> bool {
        let viewed =
            self.settings_state.as_ref().and_then(|state| self.gui_settings.providers.get(&state.agent_viewed));
        viewed.is_some_and(|settings| is_this_computer(&settings.address))
    }

    pub fn chatgpt_state(&self) -> ChatGptState {
        match &self.agent.chatgpt {
            ChatGptSignIn::Waiting => ChatGptState::Waiting,
            ChatGptSignIn::Failed(reason) => ChatGptState::Failed(reason.clone()),
            ChatGptSignIn::Idle => match self.agent_key_state(&ProviderKind::ChatGpt.into()) {
                KeyState::Checking => ChatGptState::Checking,
                KeyState::Missing => ChatGptState::SignedOut,
                KeyState::Saved => ChatGptState::SignedIn,
                KeyState::SessionOnly => ChatGptState::SignedInSessionOnly,
            },
        }
    }

    pub(in crate::app) fn chatgpt_sign_in_started(&mut self, url: String) {
        self.open_link(url);
    }

    pub(in crate::app) fn chatgpt_sign_in_ended(&mut self, error: Option<&porthmos_core::Message>) {
        self.agent.chatgpt = match error {
            Some(error) => ChatGptSignIn::Failed(error.one_line()),
            None => ChatGptSignIn::Idle,
        };
    }

    pub fn copilot_state(&self) -> CopilotState {
        match &self.agent.copilot {
            CopilotSignIn::Confirming { bytes } => CopilotState::Confirming { bytes: *bytes },
            CopilotSignIn::Downloading { done, total } => CopilotState::Downloading { done: *done, total: *total },
            CopilotSignIn::Waiting { code } => CopilotState::Waiting { code: code.clone() },
            CopilotSignIn::Failed(reason) => CopilotState::Failed(reason.clone()),
            CopilotSignIn::Idle => match self.agent_key_state(&ProviderKind::Copilot.into()) {
                KeyState::Checking => CopilotState::Checking,
                KeyState::Missing => CopilotState::SignedOut,
                KeyState::Saved => CopilotState::SignedIn,
                KeyState::SessionOnly => CopilotState::SignedInSessionOnly,
            },
        }
    }

    pub fn copilot_remove_runtime(&self) -> bool {
        self.agent.copilot_remove_runtime
    }

    pub(in crate::app) fn copilot_sign_in_ended(&mut self, error: Option<&porthmos_core::Message>) {
        self.agent.copilot = match error {
            Some(error) => CopilotSignIn::Failed(error.one_line()),
            None => CopilotSignIn::Idle,
        };
    }

    pub(in crate::app) fn providers_arrived(&mut self, statuses: &[ProviderStatus]) {
        if let Some(state) = self.settings_state.as_mut() {
            for status in statuses {
                state.agent_has_key.insert(status.provider.clone(), status.has_key);
            }
        }
    }

    pub(in crate::app) fn provider_key_saved(&mut self, provider: ProviderId, session_only: bool) {
        if session_only {
            self.agent.key_session_only.insert(provider.clone());
        } else {
            self.agent.key_session_only.remove(&provider);
        }
        self.forget_models(&provider);
        if !self.agent_provider_ids().contains(&provider) {
            return;
        }
        if self.settings_state.as_ref().is_some_and(|state| state.category == SettingsCategory::Agent) {
            self.core.send(Command::ListProviders);
            self.request_models(provider);
        }
    }

    fn view_agent_provider(&mut self, provider: ProviderId) {
        let saved = (provider == self.gui_settings.agent_provider).then(|| self.gui_settings.agent_model.clone());
        let Some(state) = self.settings_state_mut() else {
            return;
        };
        if state.agent_viewed == provider {
            return;
        }
        state.agent_viewed = provider.clone();
        state.agent_model_text = saved.unwrap_or_default();
        state.agent_key = Typed::default();
        state.message = None;
        let providers = self.gui_settings.providers.clone();
        if let Some(state) = self.settings_state_mut() {
            state.show_endpoint(&providers);
        }
        self.request_models(provider);
    }

    fn viewed_server(&self) -> Option<(ProviderId, EndpointSettings)> {
        let viewed = &self.settings_state.as_ref()?.agent_viewed;
        Some((viewed.clone(), self.gui_settings.providers.get(viewed)?))
    }

    fn refuse_setting(&mut self, text: String) {
        self.show_settings_message(Some(SettingsMessage::Error(text)));
    }

    fn save_endpoint(&mut self, provider: ProviderId, settings: EndpointSettings) -> bool {
        let moved = self
            .gui_settings
            .providers
            .get(&provider)
            .is_none_or(|old| old.address != settings.address || old.runs_here != settings.runs_here);
        let EndpointSettings { address, runs_here, context_window } = settings.clone();
        let edit = Edit::SetEndpoint { provider: provider.clone(), address, runs_here, context_window };
        if !self.save_setting(edit) {
            return false;
        }
        if moved && provider == self.gui_settings.agent_provider {
            self.agent.conversations.provider_changed();
        }
        self.gui_settings.providers.set(provider.clone(), settings.clone());
        let EndpointSettings { address, runs_here, context_window } = settings;
        self.core.send(Command::SetEndpoint { provider: provider.clone(), address, runs_here, context_window });
        self.forget_models(&provider);
        self.core.send(Command::ListProviders);
        self.request_models(provider);
        self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
        true
    }

    fn apply_endpoint(&mut self) {
        let Some((provider, old)) = self.viewed_server() else {
            return;
        };
        let Some(state) = self.settings_state.as_ref() else {
            return;
        };
        let address = state.agent_address_text.trim().to_string();
        let context = state.agent_context_text.trim().parse::<u64>().ok();
        if let Some(problem) = address_problem(&address) {
            return self.refuse_setting(problem);
        }
        let Some(context_window) = context.filter(|size| (MIN_CONTEXT_WINDOW..=MAX_CONTEXT_WINDOW).contains(size))
        else {
            let (min, max) = (MIN_CONTEXT_WINDOW.to_string(), MAX_CONTEXT_WINDOW.to_string());
            return self.refuse_setting(i18n::text_with("gui.agent.context_range", &[("min", &min), ("max", &max)]));
        };
        let runs_here = old.runs_here && old.address == address;
        self.save_endpoint(provider, EndpointSettings { address, runs_here, context_window });
    }

    fn set_runs_here(&mut self, runs_here: bool) {
        let Some((provider, old)) = self.viewed_server() else {
            return;
        };
        if runs_here && !is_this_computer(&old.address) {
            return;
        }
        self.save_endpoint(provider, EndpointSettings { runs_here, ..old });
    }

    fn add_server(&mut self) {
        let Some(state) = self.settings_state.as_ref() else {
            return;
        };
        let name = state.agent_server_name.trim().to_string();
        let address = state.agent_server_address.trim().to_string();
        let Some(provider) = ProviderId::parse(&format!("compatible:{name}")) else {
            return self.refuse_setting(i18n::text("gui.agent.server_name"));
        };
        if self.gui_settings.providers.get(&provider).is_some() {
            return self.refuse_setting(i18n::text("gui.agent.server_exists"));
        }
        if let Some(problem) = address_problem(&address) {
            return self.refuse_setting(problem);
        }
        let settings = EndpointSettings { address, runs_here: false, context_window: DEFAULT_CONTEXT_WINDOW };
        if !self.save_endpoint(provider.clone(), settings) {
            return;
        }
        if let Some(state) = self.settings_state_mut() {
            state.agent_server_name.clear();
            state.agent_server_address.clear();
        }
        self.view_agent_provider(provider);
    }

    fn remove_server(&mut self) {
        let Some((provider, _)) = self.viewed_server() else {
            return;
        };
        if provider.kind() != ProviderKind::Compatible || !self.save_setting(Edit::RemoveProvider(provider.clone())) {
            return;
        }
        self.gui_settings.providers.remove(&provider);
        self.core.send(Command::RemoveProvider { provider: provider.clone() });
        self.forget_models(&provider);
        if provider == self.gui_settings.agent_provider {
            self.use_agent_model(ProviderKind::Anthropic.into(), String::new());
        }
        self.view_agent_provider(self.gui_settings.agent_provider.clone());
    }

    fn use_viewed_provider(&mut self, model: String) {
        let Some(provider) = self.settings_state.as_ref().map(|state| state.agent_viewed.clone()) else {
            return;
        };
        self.use_agent_model(provider, model.trim().to_string());
    }

    pub fn listed(&self, list: RuleList) -> Option<Vec<String>> {
        let mut rules = match list {
            RuleList::Allow | RuleList::Deny => self.gui_settings.command_rules.clone(),
            RuleList::PolicyAllow | RuleList::PolicyDeny => self.viewed_policy()?.1.rules.clone(),
            RuleList::NeverSend => {
                let redaction = &self.gui_settings.redaction;
                return Some(match &self.settings_state.as_ref()?.never_send_host {
                    Some(host) => redaction.hosts.get(host).cloned().unwrap_or_default(),
                    None => redaction.never_send_paths.clone(),
                });
            }
        };
        Some(std::mem::take(rules_in(&mut rules, list)))
    }

    pub fn viewed_policy(&self) -> Option<(&String, &AgentPolicy)> {
        let name = self.settings_state.as_ref()?.policy_viewed.as_ref()?;
        self.gui_settings.policies.get_key_value(name)
    }

    pub fn policy_names(&self) -> Vec<String> {
        self.gui_settings.policies.keys().cloned().collect()
    }

    fn use_listed(&mut self, list: RuleList, listed: Vec<String>) -> bool {
        match list {
            RuleList::Allow | RuleList::Deny => {
                let mut rules = self.gui_settings.command_rules.clone();
                *rules_in(&mut rules, list) = listed;
                self.use_command_rules(rules)
            }
            RuleList::PolicyAllow | RuleList::PolicyDeny => {
                let Some((name, policy)) = self.viewed_policy() else {
                    return false;
                };
                let (name, mut policy) = (name.clone(), policy.clone());
                *rules_in(&mut policy.rules, list) = listed;
                let mut policies = self.gui_settings.policies.clone();
                policies.insert(name, policy);
                self.use_policies(policies)
            }
            RuleList::NeverSend => self.use_never_send(listed),
        }
    }

    fn use_never_send(&mut self, listed: Vec<String>) -> bool {
        let mut redaction = self.gui_settings.redaction.clone();
        match self.settings_state.as_ref().and_then(|state| state.never_send_host.clone()) {
            Some(host) if listed.is_empty() => {
                redaction.hosts.remove(&host);
            }
            Some(host) => {
                redaction.hosts.insert(host, listed);
            }
            None => redaction.never_send_paths = listed,
        }
        if !self.save_setting(Edit::SetRedaction(redaction.clone())) {
            return false;
        }
        self.gui_settings.redaction = redaction.clone();
        self.core.send(Command::SetRedaction { redaction });
        true
    }

    pub(crate) fn redaction_changed(&mut self, redaction: RedactionSettings) {
        self.gui_settings.redaction = redaction;
    }

    fn add_command_rule(&mut self, list: RuleList) {
        let Some(typed) = self.settings_state.as_ref().map(|state| state.rule_text(list).trim().to_string()) else {
            return;
        };
        let Some(mut listed) = self.listed(list).filter(|_| !typed.is_empty()) else {
            return;
        };
        if !listed.contains(&typed) {
            listed.push(typed);
        }
        if self.use_listed(list, listed)
            && let Some(state) = self.settings_state_mut()
        {
            state.rule_text_mut(list).clear();
        }
    }

    fn remove_command_rule(&mut self, list: RuleList, index: usize) {
        let Some(mut listed) = self.listed(list) else {
            return;
        };
        if index < listed.len() {
            listed.remove(index);
            self.use_listed(list, listed);
        }
    }

    pub(in crate::app) fn use_command_rules(&mut self, rules: CommandRules) -> bool {
        if !self.save_setting(Edit::SetCommandRules(rules.clone())) {
            return false;
        }
        self.gui_settings.command_rules = rules.clone();
        self.core.send(Command::SetCommandRules { rules });
        true
    }

    fn use_policies(&mut self, policies: AgentPolicies) -> bool {
        if !self.save_setting(Edit::SetAgentPolicies(policies.clone())) {
            return false;
        }
        self.gui_settings.policies = policies.clone();
        self.core.send(Command::SetAgentPolicies { policies });
        true
    }

    fn add_policy(&mut self) {
        let typed = self.settings_state.as_ref().and_then(|state| policy_name(&state.policy_name_text));
        let Some(name) = typed else {
            return;
        };
        let mut policies = self.gui_settings.policies.clone();
        policies
            .entry(name.clone())
            .or_insert_with(|| AgentPolicy { mode: AgentMode::Auto, rules: CommandRules::default() });
        if self.use_policies(policies)
            && let Some(state) = self.settings_state_mut()
        {
            state.policy_viewed = Some(name);
            state.policy_name_text.clear();
        }
    }

    fn change_policy(&mut self, mode: AgentMode) {
        let Some((name, _)) = self.viewed_policy() else {
            return;
        };
        let name = name.clone();
        let mut policies = self.gui_settings.policies.clone();
        if let Some(policy) = policies.get_mut(&name) {
            policy.mode = mode;
        }
        self.use_policies(policies);
    }

    fn ask_to_remove_policy(&mut self) {
        let Some((name, _)) = self.viewed_policy() else {
            return;
        };
        let name = name.clone();
        let used_by = self.manager().entries().iter().filter(|entry| entry.policy.as_ref() == Some(&name)).count();
        self.modals.push(crate::modal::Modal::ConfirmRemovePolicy { name, used_by });
    }

    pub(in crate::app) fn remove_policy(&mut self, name: &str) {
        let mut policies = self.gui_settings.policies.clone();
        policies.remove(name);
        self.use_policies(policies);
    }

    pub(in crate::app) fn use_agent_model(&mut self, provider: ProviderId, model: String) {
        let changed = provider != self.gui_settings.agent_provider;
        if !self.save_setting(Edit::SetAgentModel((!model.is_empty()).then(|| model.clone())))
            || (changed && !self.save_setting(Edit::SetAgentProvider(provider.clone())))
        {
            return;
        }
        if changed {
            self.agent.conversations.provider_changed();
        }
        self.gui_settings.agent_provider = provider.clone();
        self.gui_settings.agent_model = model.clone();
        if let Some(state) = self.settings_state_mut().filter(|state| state.agent_viewed == provider) {
            state.agent_model_text = model.clone();
        }
        self.core.send(Command::SetAgentSettings { provider, model });
        self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
    }

    fn settings_state_mut(&mut self) -> Option<&mut SettingsState> {
        self.settings_state.as_mut()
    }

    pub(in crate::app) fn choose_live_refresh(&mut self, seconds: Option<u64>) {
        let tab = porthmos_core::RefreshTab::Health;
        if let Some(seconds) = seconds
            && refresh::setting(&self.gui_settings.refresh, tab).interval_seconds != seconds
            && self.save_setting(Edit::SetRefreshInterval { tab, seconds })
        {
            refresh::setting_mut(&mut self.gui_settings.refresh, tab).interval_seconds = seconds;
        }
        let auto = seconds.is_some();
        if self.save_setting(Edit::SetRefreshAuto { tab, auto }) {
            refresh::setting_mut(&mut self.gui_settings.refresh, tab).auto = auto;
        }
    }

    pub(in crate::app) fn show_settings_message(&mut self, message: Option<SettingsMessage>) {
        match self.settings_state_mut() {
            Some(state) => state.message = message,
            None => {
                if let Some(SettingsMessage::Error(text)) = message {
                    self.push_notice(Severity::Error, text);
                }
            }
        }
    }

    pub(in crate::app) fn save_setting(&mut self, edit: Edit) -> bool {
        let Some(path) = self.config_file.clone() else {
            self.show_settings_message(Some(SettingsMessage::Error(no_config_text())));
            return false;
        };
        match file_edit::save(&path, &edit) {
            Ok(()) => true,
            Err(message) => {
                self.show_settings_message(Some(SettingsMessage::Error(message)));
                false
            }
        }
    }

    fn theme_file(&self) -> Option<PathBuf> {
        self.config_file.as_ref().map(|config| config.with_file_name(theme::file::FILE_NAME))
    }

    fn reload_palette(&mut self, theme_file: &std::path::Path) -> Vec<String> {
        let (scheme, warnings) = theme::file::load_for(theme_file, self.theme_accent, self.system_light);
        self.palette = palette_for(&ThemeSettings::default().with_scheme(scheme));
        warnings
    }

    pub(in crate::app) fn follow_system_theme(&mut self, light: bool) {
        if self.system_light == light {
            return;
        }
        self.system_light = light;
        if self.gui_settings.theme_base == ThemeBase::System
            && let Some(path) = self.theme_file()
        {
            self.reload_palette(&path);
        }
    }

    fn choose_accent(&mut self, accent: Option<porthmos_core::theme::Rgb>) {
        if !self.save_setting(Edit::SetAccent(accent)) {
            return;
        }
        self.theme_accent = accent;
        self.gui_settings.accent = accent;
        if let Some(path) = self.theme_file() {
            self.reload_palette(&path);
        }
        self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
    }

    fn choose_text_size(&mut self, size: u8) {
        let before = self.scale_factor();
        if self.save_setting(Edit::SetTextSize(size)) {
            self.gui_settings.text_size = size;
            let ratio = before / self.scale_factor();
            self.window_memory.rescaled(ratio);
            self.window_size = iced::Size::new(self.window_size.width * ratio, self.window_size.height * ratio);
            self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
        }
    }

    fn choose_theme(&mut self, base: ThemeBase) {
        let Some(path) = self.theme_file() else {
            self.show_settings_message(Some(SettingsMessage::Error(no_config_text())));
            return;
        };
        if let Err(message) = file_edit::save(&path, &Edit::SetThemeBase(base)) {
            self.show_settings_message(Some(SettingsMessage::Error(message)));
            return;
        }
        self.gui_settings.theme_base = base;
        let warnings = self.reload_palette(&path);
        let message = match warnings.first() {
            Some(warning) => SettingsMessage::Note(warning.clone()),
            None => SettingsMessage::Note(applied_note()),
        };
        self.show_settings_message(Some(message));
    }

    fn save_start_folder(&mut self, choice: StartFolder) {
        let edit = Edit::SetGuiText { key: "start_folder", value: choice.stored() };
        self.core_setting_saved(edit, |settings| settings.start_folder = choice);
        let shown = match &self.gui_settings.start_folder {
            StartFolder::Fixed(path) => path.clone(),
            _ => String::new(),
        };
        if let Some(state) = self.settings_state_mut() {
            state.start_folder_text = shown;
        }
    }

    fn core_setting_saved(&mut self, edit: Edit, apply: impl FnOnce(&mut GuiSettings)) {
        if self.save_setting(edit) {
            apply(&mut self.gui_settings);
            self.show_settings_message(Some(SettingsMessage::Note(restart_note())));
        }
    }

    fn assign_captured(&mut self, action: Action, press: &KeyPress) {
        let Some(chord) = chord_from_press(press) else {
            return;
        };
        let before = self.shortcuts.clone();
        match self.shortcuts.assign(action, chord.clone()) {
            Err(AssignError::Reserved) => {
                self.show_settings_message(Some(SettingsMessage::Error(reserved_text())));
            }
            Err(AssignError::UsedBy(owner)) => {
                let text = i18n::text_with("gui.settings.already_used", &[("name", &plain_title(owner))]);
                self.show_settings_message(Some(SettingsMessage::Error(text)));
            }
            Ok(()) => {
                let edit = Edit::SetKey { action: action.name().to_string(), chords: vec![chord.spec()] };
                if self.save_setting(edit) {
                    if let Some(state) = self.settings_state_mut() {
                        state.capturing = None;
                        state.message = None;
                    }
                } else {
                    self.shortcuts = before;
                }
            }
        }
    }

    fn reset_shortcut(&mut self, action: Action) {
        let before = self.shortcuts.clone();
        self.shortcuts.reset(action);
        if self.save_setting(Edit::ResetKey { action: action.name().to_string() }) {
            self.show_settings_message(None);
        } else {
            self.shortcuts = before;
        }
    }

    fn settings_key(&mut self, press: &KeyPress) -> Task<Message> {
        let Some(state) = self.settings_state.as_ref() else {
            return Task::none();
        };
        let capturing = state.capturing;
        if let Some(action) = capturing {
            if press.key == Key::Named(Named::Escape) {
                if let Some(state) = self.settings_state_mut() {
                    state.capturing = None;
                    state.message = None;
                }
            } else {
                self.assign_captured(action, press);
            }
            return Task::none();
        }
        let (key, modifiers) = effective(press);
        if press.key == Key::Named(Named::Escape)
            || self.shortcuts.action_for(&key, modifiers) == Some(Action::Settings)
        {
            return self.close_settings();
        }
        Task::none()
    }

    pub(in crate::app) fn settings_message(&mut self, message: Message) -> Task<Message> {
        let typed = typed_field(&message);
        let unsaved = self.settings_state.as_ref().and_then(|state| state.unsaved);
        let mut refused = None;
        if let Some(field) = unsaved.filter(|field| typed != Some(*field) && applied_field(&message) != Some(*field)) {
            self.save_unsaved(field);
            refused = self.settings_state.as_ref().and_then(|state| state.message.clone());
        }
        if let Some(state) = self.settings_state_mut() {
            state.unsaved = typed;
        }
        let task = self.handle_settings_message(message);
        if let Some(refused @ SettingsMessage::Error(_)) = refused {
            self.show_settings_message(Some(refused));
        }
        task
    }

    fn save_unsaved(&mut self, field: TypedField) {
        if let Some(state) = self.settings_state_mut() {
            state.unsaved = None;
        }
        let message = match field {
            TypedField::Editor => Message::SettingsEditorApplied,
            TypedField::CompareLimit => Message::SettingsCompareLimitApplied,
            TypedField::SearchDepth => Message::SettingsSearchDepthApplied,
            TypedField::TextSize => Message::SettingsTextSizeApplied,
            TypedField::SearchResults => Message::SettingsSearchResultsApplied,
            TypedField::Terminal => Message::SettingsTerminalApplied,
            TypedField::StartFolder => Message::SettingsStartApplied,
            TypedField::Font(role) => Message::SettingsFontApplied(role),
            TypedField::Refresh(tab) => Message::SettingsRefreshApplied(tab),
            TypedField::Logs(field) => Message::SettingsLogsApplied(field),
        };
        let _ = self.handle_settings_message(message);
    }

    pub(in crate::app) fn leave_settings(&mut self) {
        if let Some(field) = self.settings_state.as_ref().and_then(|state| state.unsaved) {
            self.save_unsaved(field);
            let refused = self.settings_state.as_ref().and_then(|state| state.message.clone());
            self.settings_state = None;
            if let Some(refused @ SettingsMessage::Error(_)) = refused {
                self.show_settings_message(Some(refused));
            }
        }
        self.settings_state = None;
    }

    fn handle_settings_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SettingsChangePressed(action) => {
                if let Some(state) = self.settings_state_mut() {
                    state.capturing = Some(action);
                    state.message = None;
                }
            }
            Message::SettingsResetPressed(action) => self.reset_shortcut(action),
            Message::SettingsEditorTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.editor_text = text;
                }
            }
            Message::SettingsEditorApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                let editor = editor_from_text(&state.editor_text);
                self.core_setting_saved(Edit::SetEditor(editor.clone()), |settings| settings.editor = editor);
            }
            Message::SettingsCompareLimitTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.compare_limit_text = text;
                }
            }
            Message::SettingsCompareLimitApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match compare_limit_from_text(&state.compare_limit_text) {
                    Some(mib) => {
                        self.core_setting_saved(Edit::SetCompareLimitMib(mib), |settings| {
                            settings.compare_limit_mib = mib
                        });
                    }
                    None => self.show_settings_message(Some(SettingsMessage::Error(compare_limit_text()))),
                }
            }
            Message::SettingsSearchDepthTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.search_depth_text = text;
                }
            }
            Message::SettingsSearchDepthApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match search_depth_from_text(&state.search_depth_text) {
                    Some(depth) => {
                        self.core_setting_saved(Edit::SetSearchMaxDepth(depth as u64), |settings| {
                            settings.search_max_depth = depth
                        });
                    }
                    None => self.show_settings_message(Some(SettingsMessage::Error(search_depth_text()))),
                }
            }
            Message::SettingsSearchResultsTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.search_results_text = text;
                }
            }
            Message::SettingsSearchResultsApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match search_results_from_text(&state.search_results_text) {
                    Some(count) => {
                        self.core_setting_saved(Edit::SetSearchMaxResults(count as u64), |settings| {
                            settings.search_max_results = count
                        });
                    }
                    None => self.show_settings_message(Some(SettingsMessage::Error(search_results_text()))),
                }
            }
            Message::SettingsTerminalTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.terminal_text = text;
                }
            }
            Message::SettingsTerminalApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                let terminal = editor_from_text(&state.terminal_text);
                if self.save_setting(Edit::SetTerminal(terminal.clone())) {
                    self.gui_settings.terminal = terminal;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsEmbeddedTerminalToggled(on) => {
                if self.save_setting(Edit::SetEmbeddedTerminal(on)) {
                    self.gui_settings.embedded_terminal = on;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsAutoUploadToggled(on) => {
                self.core_setting_saved(Edit::SetAutoUpload(on), |settings| settings.auto_upload = on);
            }
            Message::SettingsSearchPreviewToggled(on) => {
                if self.save_setting(Edit::SetSearchPreview(on)) {
                    self.gui_settings.search_preview = on;
                    self.apply_search_preview_setting(on);
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsLanguageChosen(code) => {
                if code.as_deref().is_some_and(|code| !i18n::is_available(code)) {
                    return Task::none();
                }
                if self.save_setting(Edit::SetLanguage(code.clone())) {
                    i18n::use_language(code.as_deref());
                    self.gui_settings.language = code;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsUpdateModeChosen(mode) => {
                self.core_setting_saved(Edit::SetUpdateMode(mode), |settings| settings.update_mode = mode);
            }
            Message::SettingsReopenChosen(mode) => {
                if self.save_setting(Edit::SetReopenMode(mode)) {
                    self.gui_settings.reopen = mode;
                    self.core.send(Command::SetReopenMode { mode });
                    if mode == ReopenMode::Off {
                        self.reopen_offer.clear();
                    }
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsReconnectToggled(on) => {
                if self.save_setting(Edit::SetReconnect(on)) {
                    self.gui_settings.reconnect = on;
                    self.core.send(Command::SetReconnect { enabled: on });
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsRefreshToggled(tab, auto) => {
                if self.save_setting(Edit::SetRefreshAuto { tab, auto }) {
                    refresh::setting_mut(&mut self.gui_settings.refresh, tab).auto = auto;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsRefreshTyped(tab, text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.refresh_text[refresh::index(tab)] = text;
                }
            }
            Message::SettingsRefreshApplied(tab) => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match refresh_seconds_from_text(&state.refresh_text[refresh::index(tab)]) {
                    Some(seconds) => {
                        if self.save_setting(Edit::SetRefreshInterval { tab, seconds }) {
                            refresh::setting_mut(&mut self.gui_settings.refresh, tab).interval_seconds = seconds;
                            self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                        }
                    }
                    None => self.show_settings_message(Some(SettingsMessage::Error(refresh_seconds_text()))),
                }
            }
            Message::SettingsLogsTyped(field, text) => {
                if let Some(state) = self.settings_state_mut() {
                    match field {
                        LogsField::MaxLines => state.logs_max_text = text,
                        LogsField::InitialLines => state.logs_initial_text = text,
                    }
                }
            }
            Message::SettingsLogsApplied(field) => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                let applied = match field {
                    LogsField::MaxLines => logs_max_lines_from_text(&state.logs_max_text)
                        .map(|lines| (Edit::SetLogsMaxLines(lines), lines)),
                    LogsField::InitialLines => logs_initial_lines_from_text(&state.logs_initial_text)
                        .map(|lines| (Edit::SetLogsInitialLines(lines), lines)),
                };
                match applied {
                    Some((edit, lines)) => {
                        if self.save_setting(edit) {
                            match field {
                                LogsField::MaxLines => {
                                    self.gui_settings.logs.max_lines = lines;
                                    self.logs.trim_all(lines as usize);
                                }
                                LogsField::InitialLines => self.gui_settings.logs.initial_lines = lines,
                            }
                            self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                        }
                    }
                    None => self.show_settings_message(Some(SettingsMessage::Error(logs_range_text(field)))),
                }
            }
            Message::SettingsThemeChosen(base) => self.choose_theme(base),
            Message::SettingsAccentChosen(accent) => self.choose_accent(accent),
            Message::SettingsTextSizeTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.text_size_text = text;
                }
            }
            Message::SettingsTextSizeApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match text_size_from_text(&state.text_size_text) {
                    Some(size) => self.choose_text_size(size),
                    None => self.show_settings_message(Some(SettingsMessage::Error(text_size_text()))),
                }
            }
            Message::SettingsRowDensityChosen(density) => {
                if self.save_setting(Edit::SetRowDensity(density.name())) {
                    self.gui_settings.row_density = density;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsDateFormatChosen(format) => {
                let edit = Edit::SetGuiText { key: "date_format", value: Some(format.name().to_string()) };
                if self.save_setting(edit) {
                    self.gui_settings.date_format = format;
                    self.show_settings_message(Some(SettingsMessage::Note(applied_note())));
                }
            }
            Message::SettingsStartChosen(choice) => self.save_start_folder(choice),
            Message::SettingsStartTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.start_folder_text = text;
                }
            }
            Message::SettingsStartApplied => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                match start_folder_from_text(&state.start_folder_text) {
                    Some(choice) => self.save_start_folder(choice),
                    None => self.show_settings_message(Some(SettingsMessage::Error(start_folder_text()))),
                }
            }
            Message::SettingsFontTyped(role, text) => {
                if let Some(state) = self.settings_state_mut() {
                    match role {
                        FontRole::Terminal => state.terminal_font_text = text,
                        FontRole::Code => state.code_font_text = text,
                    }
                }
            }
            Message::SettingsFontApplied(role) => {
                let Some(state) = self.settings_state.as_ref() else {
                    return Task::none();
                };
                let text = match role {
                    FontRole::Terminal => &state.terminal_font_text,
                    FontRole::Code => &state.code_font_text,
                };
                let name = Some(text.trim()).filter(|name| !name.is_empty()).map(str::to_string);
                match name.as_deref().and_then(check_font) {
                    Some(problem) => {
                        self.show_settings_message(Some(SettingsMessage::Error(font_problem_text(problem))))
                    }
                    None => {
                        let edit = Edit::SetGuiText { key: role.key(), value: name.clone() };
                        self.core_setting_saved(edit, |settings| match role {
                            FontRole::Terminal => settings.terminal_font = name,
                            FontRole::Code => settings.code_font = name,
                        });
                    }
                }
            }
            Message::SettingsSearchTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.search = text;
                    state.capturing = None;
                }
                return operation::snap_to(App::settings_list_id(), RelativeOffset::START);
            }
            Message::SettingsKeysForChosen(platform) => {
                if let Some(state) = self.settings_state_mut() {
                    state.keys_for = platform;
                }
            }
            Message::SettingsResetAllPressed => {
                let changed: Vec<Action> = Action::all().filter(|action| self.shortcuts.is_modified(*action)).collect();
                for action in changed {
                    self.reset_shortcut(action);
                }
            }
            Message::SettingsImportPressed => {
                let shown = self.perform(Action::ShowConnections);
                let opened = self.update(Message::ImportPressed);
                return Task::batch([shown, opened]);
            }
            Message::SettingsAgentPageChosen(page) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_page = page;
                    state.message = None;
                }
            }
            Message::SettingsCategoryChosen(category) => {
                let Some(state) = self.settings_state_mut() else {
                    return Task::none();
                };
                state.category = category;
                state.search.clear();
                state.capturing = None;
                state.message = None;
                state.agent_key = Typed::default();
                if category == SettingsCategory::Agent {
                    let viewed = state.agent_viewed.clone();
                    self.core.send(Command::ListProviders);
                    self.request_models(viewed.clone());
                    for server in self.gui_settings.providers.ids() {
                        let wanted = matches!(self.agent_models(&server), None | Some(ModelList::Failed(_)));
                        if server != viewed && wanted {
                            self.request_models(server);
                        }
                    }
                }
                return operation::snap_to(App::settings_list_id(), RelativeOffset::START);
            }
            Message::SettingsAgentProviderChosen(provider) => self.view_agent_provider(provider),
            Message::SettingsAgentModelChosen(model) => self.use_viewed_provider(model),
            Message::SettingsAgentModelsRefreshed => {
                if let Some(viewed) = self.settings_state.as_ref().map(|state| state.agent_viewed.clone()) {
                    self.request_models(viewed);
                }
            }
            Message::ChatGptSignInPressed => {
                self.agent.chatgpt = ChatGptSignIn::Waiting;
                self.core.send(Command::ChatGptSignIn);
            }
            Message::ChatGptSignOutPressed => {
                self.agent.chatgpt = ChatGptSignIn::Idle;
                self.core.send(Command::ChatGptSignOut);
            }
            Message::ChatGptUsagePressed => self.open_link(porthmos_core::CHATGPT_USAGE_URL.to_string()),
            Message::CopilotSignInPressed => {
                self.agent.copilot = CopilotSignIn::Waiting { code: String::new() };
                self.core.send(Command::CopilotSignIn { download_confirmed: false });
            }
            Message::CopilotDownloadConfirmed => {
                if let CopilotSignIn::Confirming { bytes } = self.agent.copilot {
                    self.agent.copilot = CopilotSignIn::Downloading { done: 0, total: bytes };
                    self.core.send(Command::CopilotSignIn { download_confirmed: true });
                }
            }
            Message::CopilotCancelPressed => {
                self.agent.copilot = CopilotSignIn::Idle;
                self.core.send(Command::CopilotCancel);
            }
            Message::CopilotSignOutPressed => {
                self.agent.copilot = CopilotSignIn::Idle;
                let remove_runtime = self.agent.copilot_remove_runtime;
                self.core.send(Command::CopilotSignOut { remove_runtime });
            }
            Message::CopilotRemoveToggled(remove) => self.agent.copilot_remove_runtime = remove,
            Message::CopilotPagePressed => self.open_link("https://github.com/login/device".to_string()),
            Message::CopilotUsagePressed => self.open_link(COPILOT_USAGE_URL.to_string()),
            Message::CopilotAppsPressed => self.open_link("https://github.com/settings/applications".to_string()),
            Message::CopilotLicensePressed => {
                self.open_link(porthmos_core::copilot_runtime::COPILOT_LICENSE_URL.to_string());
            }
            Message::SettingsRuleTyped(list, text) => {
                if let Some(state) = self.settings_state_mut() {
                    *state.rule_text_mut(list) = text;
                }
            }
            Message::SettingsPolicyNameTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.policy_name_text = text;
                }
            }
            Message::SettingsPolicyChosen(name) => {
                if let Some(state) = self.settings_state_mut() {
                    state.policy_viewed = Some(name);
                    state.policy_allow_text.clear();
                    state.policy_deny_text.clear();
                }
            }
            Message::SettingsPolicyAdded => self.add_policy(),
            Message::SettingsPolicyModeChosen(mode) => self.change_policy(mode),
            Message::SettingsPolicyRemoved => self.ask_to_remove_policy(),
            Message::SettingsNeverSendHost(host) => {
                if let Some(state) = self.settings_state_mut() {
                    state.never_send_host = host;
                }
            }
            Message::SettingsRuleAdded(list) => self.add_command_rule(list),
            Message::SettingsRuleRemoved(list, index) => self.remove_command_rule(list, index),
            Message::SettingsAgentModelTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_model_text = text;
                }
            }
            Message::SettingsAgentModelApplied => {
                if let Some(typed) = self.settings_state.as_ref().map(|state| state.agent_model_text.clone()) {
                    self.use_viewed_provider(typed);
                }
            }
            Message::SettingsAgentKeyTyped(provider, typed) => {
                if let Some(state) = self.settings_state_mut().filter(|state| state.agent_viewed == provider) {
                    state.agent_key = typed;
                }
            }
            Message::SettingsAgentKeySaved(provider) => {
                let saved = self.gui_settings.providers.get(&provider).map(|settings| settings.address);
                let Some(state) = self.settings_state_mut().filter(|state| state.agent_viewed == provider) else {
                    return Task::none();
                };
                if state.agent_key.as_str().trim().is_empty() {
                    return Task::none();
                }
                if saved.is_some_and(|address| address != state.agent_address_text.trim()) {
                    self.refuse_setting(i18n::text("gui.agent.apply_address_first"));
                    return Task::none();
                }
                let key = ProviderKey::new(std::mem::take(&mut state.agent_key).into_string());
                self.core.send(Command::SetProviderKey { provider, key });
            }
            Message::SettingsAgentKeyRemoved(provider) => {
                let Some(state) = self.settings_state_mut().filter(|state| state.agent_viewed == provider) else {
                    return Task::none();
                };
                state.agent_key = Typed::default();
                let key = ProviderKey::new(String::new());
                self.core.send(Command::SetProviderKey { provider, key });
            }
            Message::SettingsEndpointAddressTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_address_text = text;
                }
            }
            Message::SettingsEndpointContextTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_context_text = text;
                }
            }
            Message::SettingsEndpointApplied => self.apply_endpoint(),
            Message::SettingsEndpointRunsHere(runs_here) => self.set_runs_here(runs_here),
            Message::SettingsServerNameTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_server_name = text;
                }
            }
            Message::SettingsServerAddressTyped(text) => {
                if let Some(state) = self.settings_state_mut() {
                    state.agent_server_address = text;
                }
            }
            Message::SettingsServerAdded => self.add_server(),
            Message::SettingsServerRemoved => self.remove_server(),
            _ => {}
        }
        Task::none()
    }

    pub fn reopen_choices() -> [(ReopenMode, String); 3] {
        [
            (ReopenMode::Off, tr("Don't reopen")),
            (ReopenMode::Ask, tr("Offer to reopen")),
            (ReopenMode::Auto, tr("Reopen automatically")),
        ]
    }

    pub fn language_choices() -> Vec<(Option<String>, String)> {
        let mut choices = vec![(None, tr("Automatic"))];
        choices.extend(
            i18n::available_languages()
                .iter()
                .map(|language| (Some(language.code.to_string()), language.name.to_string())),
        );
        choices
    }

    pub fn theme_choices() -> [(ThemeBase, String); 4] {
        [
            (ThemeBase::System, tr("Match system")),
            (ThemeBase::Dark, tr("Dark")),
            (ThemeBase::Light, tr("Light")),
            (ThemeBase::HighContrast, tr("High contrast")),
        ]
    }

    pub fn update_mode_choices() -> [(UpdateMode, String); 3] {
        [(UpdateMode::Auto, tr("Automatic")), (UpdateMode::Notify, tr("Notify only")), (UpdateMode::Off, tr("Never"))]
    }
}

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use iced::Task;
use iced::widget::Id;
use iced::widget::operation::{self, RelativeOffset};
use iced::widget::text_editor::{Action as Edit, Content, Motion};
use porthmos_core::conversations::{ConversationInfo, SavedStep};
use porthmos_core::{
    AgentId, AgentMode, CardAnswer, CardId, Command, ModelInfo, ProviderId, ProviderKind, RequestId, Severity,
    default_agent_model, i18n, mode_ceiling, stricter,
};

use porthmos_core::i18n::label as tr;

use super::{App, Message};

const MAX_SELECTION_CHARS: usize = 4000;
const MAX_LOG_LINES: usize = 60;
use crate::agent::{Conversations, Entry};
use crate::modal::Modal;
use crate::settings_view::{ChatGptSignIn, CopilotSignIn, ModelList, PROVIDERS};
use crate::shortcuts::{self, Action};
use crate::view::agent::{Readiness, provider_label, readiness};
use crate::view::settings::warned_model_label;
use crate::view::text_fit::fit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelModel {
    pub provider: ProviderId,
    pub model: String,
    label: String,
}

impl PanelModel {
    fn new(provider: ProviderId, model: &str, name: &str) -> Self {
        let service = provider_label(&provider);
        let label = if name.is_empty() { service } else { format!("{service} \u{b7} {name}") };
        Self { provider, model: model.to_string(), label }
    }
}

impl std::fmt::Display for PanelModel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.label)
    }
}

const MODEL_CELLS: usize = 28;

pub struct SavedList {
    pub connection: String,
    pub list: Option<Vec<ConversationInfo>>,
    pub filter: String,
    /// The chat being renamed and the name typed so far.
    pub renaming: Option<(String, String)>,
}

impl SavedList {
    /// The saved chats whose title contains what was typed, ignoring case.
    pub fn shown(&self) -> impl Iterator<Item = &ConversationInfo> {
        let wanted = self.filter.trim().to_lowercase();
        self.list.iter().flatten().filter(move |info| info.title.to_lowercase().contains(&wanted))
    }
}

#[derive(Default)]
pub struct AgentPanel {
    open: bool,
    pub(in crate::app) conversations: Conversations,
    drafts: HashMap<String, Content>,
    pub(in crate::app) key_session_only: HashSet<ProviderId>,
    pub(in crate::app) chatgpt: ChatGptSignIn,
    pub(in crate::app) copilot: CopilotSignIn,
    pub(in crate::app) copilot_remove_runtime: bool,
    models: HashMap<ProviderId, ModelList>,
    model_requests: HashMap<ProviderId, RequestId>,
    last_model_request: RequestId,
    pub(in crate::app) escaped: bool,
    queued: HashMap<String, String>,
    // A model picked for one connection's chat; the Settings choice is only the default.
    model_for: HashMap<String, (ProviderId, String)>,
    pub(in crate::app) decline_reason: String,
    sudo_password: String,
    mode_menu_open: bool,
    shown: Option<String>,
    shown_card: Option<CardId>,
    blank: Content,
    saved: Option<SavedList>,
}

impl App {
    pub fn agent_stream_id() -> Id {
        Id::new("agent-stream")
    }

    pub fn agent_composer_id() -> Id {
        Id::new("agent-composer")
    }

    pub fn agent_card_body_id() -> Id {
        Id::new("agent-card-body")
    }

    pub fn agent_open(&self) -> bool {
        self.agent.open
    }

    pub fn agent_provider(&self) -> ProviderKind {
        self.agent_chosen().provider.kind()
    }

    pub fn agent_provider_ids(&self) -> Vec<ProviderId> {
        let cloud = PROVIDERS.into_iter().map(ProviderId::from);
        cloud.chain(self.gui_settings.providers.ids()).collect()
    }

    pub fn agent_models(&self, provider: &ProviderId) -> Option<&ModelList> {
        self.agent.models.get(provider)
    }

    pub fn agent_choices(&self) -> Vec<PanelModel> {
        let mut choices = Vec::new();
        for provider in self.agent_provider_ids() {
            if let Some(ModelList::Ready(models)) = self.agent.models.get(&provider) {
                choices.extend(models.iter().filter(|model| model.tools != Some(false)).map(|model| {
                    PanelModel::new(provider.clone(), &model.id, &warned_model_label(model, MODEL_CELLS))
                }));
            }
        }
        choices
    }

    /// The model the Settings page names as the default for every chat.
    pub fn agent_default_choice(&self) -> PanelModel {
        self.panel_model(self.gui_settings.agent_provider.clone(), self.gui_settings.agent_model.clone())
    }

    /// The model this connection's chat uses: its own pick, or the default.
    pub fn agent_chosen(&self) -> PanelModel {
        let own = self.agent_name().and_then(|name| self.agent.model_for.get(name));
        match own {
            Some((provider, model)) => self.panel_model(provider.clone(), model.clone()),
            None => self.agent_default_choice(),
        }
    }

    fn panel_model(&self, provider: ProviderId, saved: String) -> PanelModel {
        let saved = saved.as_str();
        let model = if saved.is_empty() { default_agent_model(provider.kind()) } else { saved };
        let listed =
            self.agent_choices().into_iter().find(|choice| choice.provider == provider && choice.model == model);
        listed.unwrap_or_else(|| PanelModel::new(provider, model, &fit(model, MODEL_CELLS)))
    }

    pub fn agent_selector_options(&self) -> Vec<PanelModel> {
        let mut options = self.agent_choices();
        let chosen = self.agent_chosen();
        if !options.contains(&chosen) {
            options.insert(0, chosen);
        }
        options
    }

    pub fn agent_selector_enabled(&self) -> bool {
        let shown = self.agent_name().and_then(|name| self.agent.conversations.get(name));
        shown.is_none_or(|conversation| !conversation.running && conversation.card.is_none())
    }

    pub fn agent_mode(&self) -> AgentMode {
        if self.agent_readiness() == Readiness::Production {
            return AgentMode::Ask;
        }
        let shown = self.sessions.active();
        let chosen =
            shown.map_or_else(AgentMode::default, |session| self.agent.conversations.mode(&session.name, session.id));
        stricter(chosen, self.agent_mode_ceiling())
    }

    pub fn agent_policy(&self) -> Option<&str> {
        let name = &self.sessions.active()?.name;
        self.manager().entries().iter().find(|entry| &entry.name == name)?.policy.as_deref()
    }

    pub fn agent_mode_ceiling(&self) -> AgentMode {
        mode_ceiling(&self.gui_settings.policies, self.agent_policy())
    }

    pub fn agent_mode_menu_open(&self) -> bool {
        self.agent.mode_menu_open
    }

    pub fn agent_mode_menu_toggled(&mut self, open: bool) {
        self.agent.mode_menu_open = open;
    }

    pub fn agent_mode_selectable(&self) -> bool {
        self.agent_readiness() == Readiness::Ready && self.agent_selector_enabled()
    }

    pub fn agent_mode_warning(&self) -> Option<String> {
        (self.agent_mode() == AgentMode::Allow).then(|| i18n::text("gui.agent.mode.warning"))
    }

    pub(in crate::app) fn agent_mode_picked(&mut self, mode: AgentMode) {
        if !self.agent_mode_selectable() {
            return;
        }
        if let Some((name, session)) = self.sessions.active().map(|session| (session.name.clone(), session.id)) {
            self.agent.conversations.set_mode(&name, session, mode);
        }
    }

    pub(in crate::app) fn agent_selector_opened(&mut self) {
        for id in self.agent_provider_ids() {
            if matches!(self.agent.models.get(&id), None | Some(ModelList::Failed(_))) {
                self.request_models(id);
            }
        }
    }

    pub(in crate::app) fn agent_model_picked(&mut self, provider: ProviderId, model: String) {
        let chosen = self.agent_chosen();
        let unchanged = chosen.provider == provider && chosen.model == model;
        if self.agent_selector_enabled()
            && !unchanged
            && let Some(name) = self.agent_name().map(str::to_string)
        {
            if provider != chosen.provider {
                self.agent.conversations.provider_changed_for(&name);
            }
            self.agent.model_for.insert(name, (provider, model));
        }
    }

    pub(in crate::app) fn forget_models(&mut self, provider: &ProviderId) {
        self.agent.models.remove(provider);
        self.next_model_request(provider.clone());
    }

    pub fn agent_models_request(&self, provider: &ProviderId) -> RequestId {
        self.agent.model_requests.get(provider).copied().unwrap_or_default()
    }

    fn next_model_request(&mut self, provider: ProviderId) -> RequestId {
        self.agent.last_model_request += 1;
        self.agent.model_requests.insert(provider, self.agent.last_model_request);
        self.agent.last_model_request
    }

    pub(in crate::app) fn request_models(&mut self, provider: ProviderId) {
        self.agent.models.insert(provider.clone(), ModelList::Loading);
        let request = self.next_model_request(provider.clone());
        self.core.send(Command::ListModels { provider, request });
    }

    pub(in crate::app) fn models_arrived(
        &mut self, provider: ProviderId, request: RequestId, outcome: Result<Vec<ModelInfo>, porthmos_core::Message>,
        needs_key: bool,
    ) {
        if request != self.agent_models_request(&provider) {
            return;
        }
        let list = match outcome {
            Ok(models) => ModelList::Ready(models),
            Err(_) if needs_key => ModelList::NeedsKey,
            Err(message) => ModelList::Failed(message.one_line()),
        };
        self.agent.models.insert(provider, list);
    }

    pub fn agent_saved(&self) -> Option<&SavedList> {
        self.agent.saved.as_ref().filter(|saved| self.agent_name() == Some(saved.connection.as_str()))
    }

    fn toggle_saved(&mut self) {
        if self.agent_saved().is_some() {
            self.agent.saved = None;
        } else if let Some(connection) = self.agent_name().map(str::to_string) {
            self.agent.saved =
                Some(SavedList { connection: connection.clone(), list: None, filter: String::new(), renaming: None });
            self.core.send(Command::ListConversations { connection });
        }
    }

    pub(in crate::app) fn conversations_listed(&mut self, connection: &str, list: Vec<ConversationInfo>) {
        if let Some(saved) = self.agent.saved.as_mut().filter(|saved| saved.connection == connection) {
            saved.list = Some(list);
        }
    }

    fn open_saved(&mut self, id: String) {
        let Some((session, name)) = self.sessions.active().map(|session| (session.id, session.name.clone())) else {
            return;
        };
        if let Some(agent) = self.agent.conversations.open_saved(&name, session) {
            self.core.send(Command::OpenConversation { agent, session, id });
        }
    }

    pub(in crate::app) fn conversation_opened(&mut self, agent: AgentId, steps: Vec<SavedStep>) {
        if let Some(replaced) = self.agent.conversations.opened(agent, steps) {
            self.core.send(Command::AgentReset { agent: replaced });
        }
        self.agent.saved = None;
        self.agent.shown = None;
    }

    fn ask_to_delete_saved(&mut self, id: String) {
        let Some(saved) = self.agent_saved() else {
            return;
        };
        let Some(info) = saved.list.iter().flatten().find(|info| info.id == id) else {
            return;
        };
        let (connection, title) = (saved.connection.clone(), info.title.clone());
        self.modals.push(Modal::ConfirmDeleteConversation { connection, id, title });
    }

    pub fn agent_conversations(&self) -> &Conversations {
        &self.agent.conversations
    }

    pub fn agent_name(&self) -> Option<&str> {
        self.sessions.active().map(|session| session.name.as_str())
    }

    pub fn agent_draft(&self) -> &Content {
        self.agent_name().and_then(|name| self.agent.drafts.get(name)).unwrap_or(&self.agent.blank)
    }

    pub fn agent_readiness(&self) -> Readiness {
        let session = self.sessions.active();
        let entry = session.and_then(|session| {
            self.manager().entries().iter().find(|entry| entry.name == session.name && !entry.source.is_orphan_labels())
        });
        readiness(session, entry, self.gui_settings.providers.runs_locally(&self.agent_chosen().provider))
    }

    /// The whole chat as plain text, for pasting into a ticket or a note.
    pub fn agent_conversation_text(&self) -> Option<String> {
        let entries = &self.agent.conversations.get(self.agent_name()?)?.entries;
        let lines: Vec<String> = entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::User(text) => Some(format!("You: {text}")),
                Entry::Answer(text) => Some(format!("Agent: {text}")),
                Entry::Tool(row) => Some(format!("  [{}]", crate::view::agent::step_label(&row.name, &row.arguments))),
                _ => None,
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n\n"))
    }

    pub fn agent_copy_text(&self, index: usize) -> Option<String> {
        match self.agent.conversations.get(self.agent_name()?)?.entries.get(index)? {
            Entry::Answer(answer) => Some(answer.clone()),
            Entry::Tool(row) => row.output.as_ref().map(|output| output.as_str().to_string()),
            _ => None,
        }
    }

    pub(in crate::app) fn toggle_agent(&mut self) {
        let fits = self.agent_fits();
        if let Err(needed) = fits {
            let width = needed.to_string();
            self.push_notice(Severity::Info, i18n::text_with("gui.agent.too_narrow", &[("width", &width)]));
        }
        self.agent.open = !self.agent.open && fits.is_ok();
    }

    pub(in crate::app) fn agent_snap(&mut self) -> Task<Message> {
        let drawn = self.frame().agent > 0.0;
        let shown = self.agent_name().filter(|_| drawn).map(str::to_string);
        let card = shown
            .as_deref()
            .and_then(|name| self.agent.conversations.get(name)?.card.as_ref())
            .map(|card| card.approval.id);
        let new_card = card.is_some() && card != self.agent.shown_card;
        self.agent.shown_card = card;
        let top =
            if new_card { operation::snap_to(Self::agent_card_body_id(), RelativeOffset::START) } else { Task::none() };
        if shown == self.agent.shown {
            return top;
        }
        self.agent.shown = shown;
        let end = if self.agent.shown.is_some() { Self::agent_stream_end() } else { Task::none() };
        Task::batch([top, end])
    }

    fn agent_stream_end() -> Task<Message> {
        operation::snap_to(Self::agent_stream_id(), RelativeOffset::END)
    }

    pub(in crate::app) fn agent_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AgentComposer(edit) => self.edit_agent_draft(edit),
            Message::AgentComposerKey(press) => {
                let (key, modifiers) = shortcuts::effective(&press);
                if matches!(
                    self.shortcuts.action_for(&key, modifiers),
                    Some(
                        Action::ToggleAgent
                            | Action::TerminalToggle
                            | Action::Palette
                            | Action::Settings
                            | Action::Quit
                    )
                ) {
                    return self.press_key(press);
                }
            }
            Message::AgentComposerEscaped => {
                self.agent.escaped = true;
                return self.update(Message::AgentStopPressed);
            }
            Message::AgentScrolled { at_end: true } => return Self::agent_stream_end(),
            Message::AgentSendPressed => {
                let draft = self.agent_name().and_then(|name| self.agent.drafts.get(name)).map(|draft| draft.text());
                self.send_to_agent(draft.unwrap_or_default().trim().to_string());
            }
            Message::AgentContinuePressed => self.send_to_agent(tr("Please continue.")),
            Message::AgentStopPressed => {
                let running = self
                    .agent_name()
                    .and_then(|name| self.agent.conversations.get(name))
                    .and_then(|conversation| conversation.running_agent());
                if let Some(agent) = running {
                    if let Some(name) = self.agent_name().map(str::to_string) {
                        self.agent.queued.remove(&name);
                    }
                    self.core.send(Command::AgentCancel { agent });
                }
            }
            Message::AgentSavedPressed => self.toggle_saved(),
            Message::AgentSavedRenamePressed(id) => {
                if let Some(saved) = self.agent.saved.as_mut() {
                    let title = saved.list.iter().flatten().find(|info| info.id == id).map(|info| info.title.clone());
                    saved.renaming = title.map(|title| (id, title));
                }
            }
            Message::AgentSavedRenameTyped(text) => {
                if let Some((_, typed)) = self.agent.saved.as_mut().and_then(|saved| saved.renaming.as_mut()) {
                    *typed = text;
                }
            }
            Message::AgentSavedRenameSubmitted => {
                if let Some(saved) = self.agent.saved.as_mut()
                    && let Some((id, title)) = saved.renaming.take()
                {
                    let connection = saved.connection.clone();
                    self.core.send(Command::RenameConversation { connection, id, title });
                }
            }
            Message::AgentSudoPasswordTyped(text) => self.agent.sudo_password = text,
            Message::AgentDeclineReasonTyped(text) => self.agent.decline_reason = text,
            Message::AgentSavedFilterTyped(text) => {
                if let Some(saved) = self.agent.saved.as_mut() {
                    saved.filter = text;
                }
            }
            Message::AgentSavedChosen(id) => self.open_saved(id),
            Message::AgentSavedDeletePressed(id) => self.ask_to_delete_saved(id),
            Message::AgentNewChatPressed => {
                self.agent.saved = None;
                let Some(name) = self.agent_name().map(str::to_string) else {
                    return Task::none();
                };
                if let Some(agent) = self.agent.conversations.reset(&name) {
                    self.core.send(Command::AgentReset { agent });
                }
            }
            Message::AgentCardAnswered(answer) => self.answer_agent_card(answer),
            Message::AgentCardOpened => {
                if let Some(name) = self.agent_name().map(str::to_string) {
                    self.agent.conversations.open(&name, Instant::now());
                }
            }
            Message::AgentRowToggled(id) => {
                if let Some(name) = self.agent_name().map(str::to_string) {
                    self.agent.conversations.toggle_row(&name, &id);
                }
            }
            Message::AgentStepsToggled(index) => {
                if let Some(name) = self.agent_name().map(str::to_string) {
                    self.agent.conversations.toggle_steps(&name, index);
                }
            }
            Message::AgentSuggestionChosen(question) => return self.suggest_to_agent(question),
            Message::AgentCopyPressed(index) => {
                return self.agent_copy_text(index).map_or_else(Task::none, iced::clipboard::write);
            }
            Message::AgentOpenSettings => return self.open_agent_settings(),
            _ => {}
        }
        Task::none()
    }

    pub(in crate::app) fn agent_refused(&mut self, agent: AgentId, message: String, needs_settings: bool) {
        let Some((name, refused)) = self.agent.conversations.refused(agent, message, needs_settings) else {
            return;
        };
        let newer = self.agent.drafts.get(&name).map(|draft| draft.text().trim_end().to_string());
        let restored = match newer.filter(|newer| !newer.is_empty()) {
            Some(newer) => format!("{refused}\n{newer}"),
            None => refused,
        };
        let mut draft = Content::with_text(&restored);
        draft.perform(Edit::Move(Motion::DocumentEnd));
        self.agent.drafts.insert(name, draft);
    }

    fn edit_agent_draft(&mut self, edit: Edit) {
        let Some(name) = self.agent_name().map(str::to_string) else {
            return;
        };
        if matches!(edit, Edit::Click(_)) {
            self.dismiss_inline_editors();
            self.drawer.focused = false;
        }
        self.agent.drafts.entry(name).or_default().perform(edit);
    }

    pub(in crate::app) fn ask_agent_about_selection(&mut self) -> Task<Message> {
        let Some(selection) = self.terminal_copy_text() else {
            return Task::none();
        };
        let shown: String = selection.chars().take(MAX_SELECTION_CHARS).collect();
        let question = format!("{}\n```\n{}\n```\n", tr("What does this terminal output mean?"), shown.trim_end());
        self.ask_agent_with(question)
    }

    pub(in crate::app) fn ask_agent_with(&mut self, question: String) -> Task<Message> {
        if self.frame().agent == 0.0 {
            self.toggle_agent();
        }
        self.suggest_to_agent(question)
    }

    /// The end of the log on screen as a question, when that log is from the server the chat is about.
    pub fn agent_log_question(&self) -> Option<String> {
        let state = self.logs();
        let active = self.sessions.active()?.id;
        let same_server = state.running.is_some_and(|(_, session)| session == active);
        if !same_server || state.view_len() == 0 {
            return None;
        }
        let text = crate::logs_view::save_text(state, crate::view::logs::skipped_text);
        let lines: Vec<&str> = text.lines().collect();
        let tail = lines[lines.len().saturating_sub(MAX_LOG_LINES)..].join("\n");
        let tail: String = tail.chars().rev().take(MAX_SELECTION_CHARS).collect::<Vec<_>>().into_iter().rev().collect();
        Some(format!("{}\n```\n{tail}\n```\n", tr("What is going wrong in this log?")))
    }

    pub fn agent_process_question(&self) -> Option<String> {
        let pid = self.health.selected?;
        let active = self.sessions.active()?.id;
        if self.health.session != Some(active) {
            return None;
        }
        let Some(porthmos_core::MonitorState::Snapshot(snapshot)) = self.health.state.as_ref() else {
            return None;
        };
        let process = snapshot.processes.iter().find(|process| process.pid == pid)?;
        let name: String = process.name.chars().filter(|character| !character.is_control()).take(80).collect();
        Some(porthmos_core::i18n::text_with("gui.agent.ask_process", &[("pid", &pid.to_string()), ("name", &name)]))
    }

    pub fn agent_file_question(&self) -> Option<String> {
        let entry = self.sessions.active()?.pane.panel.cursor_entry()?;
        let path = entry.path.to_string_lossy();
        if path.chars().any(char::is_control) {
            return None;
        }
        let key = if entry.is_dir { "gui.agent.ask_folder" } else { "gui.agent.ask_file" };
        Some(porthmos_core::i18n::text_with(key, &[("path", &path)]))
    }

    pub fn agent_service_question(&self) -> Option<String> {
        let unit = self.services.selected.as_ref()?;
        (self.health_target() == Some(self.sessions.active()?.id))
            .then(|| porthmos_core::i18n::text_with("gui.agent.ask_service", &[("unit", unit)]))
    }

    fn suggest_to_agent(&mut self, question: String) -> Task<Message> {
        let Some(name) = self.agent_name().map(str::to_string) else {
            return Task::none();
        };
        let typed = self.agent_draft().text().trim_end().to_string();
        let text = if typed.is_empty() { question } else { format!("{typed}\n{question}") };
        let mut draft = Content::with_text(&text);
        draft.perform(Edit::Move(Motion::DocumentEnd));
        self.agent.drafts.insert(name, draft);
        self.dismiss_inline_editors();
        self.drawer.focused = false;
        operation::focus(Self::agent_composer_id())
    }

    fn answer_agent_card(&mut self, answer: CardAnswer) {
        let Some(name) = self.agent_name().map(str::to_string) else {
            return;
        };
        let always = (answer == CardAnswer::Remember)
            .then(|| self.agent.conversations.card_mut(&name))
            .flatten()
            .and_then(|card| match &card.approval.ask {
                porthmos_core::ApprovalAsk::Run { command, rememberable: true, .. }
                    if porthmos_core::changes_server(&card.approval.tool) =>
                {
                    porthmos_core::CommandRules::allowing(command.as_str())
                }
                _ => None,
            });
        if let Some((agent, card)) = self.agent.conversations.answer(&name, answer, Instant::now()) {
            if let Some(patterns) = always {
                let mut rules = self.gui_settings().command_rules.clone();
                for pattern in patterns {
                    if !rules.allow.contains(&pattern) {
                        rules.allow.push(pattern);
                    }
                }
                self.use_command_rules(rules);
            }
            let said = std::mem::take(&mut self.agent.decline_reason);
            let reason = (answer == CardAnswer::Decline && !said.trim().is_empty()).then_some(said);
            let password = std::mem::take(&mut self.agent.sudo_password);
            let sudo_password = (answer != CardAnswer::Decline && !password.is_empty())
                .then(|| porthmos_core::Passphrase::new(password));
            self.core.send(Command::AgentDecide { agent, card, answer, reason, sudo_password });
        }
    }

    pub fn agent_sudo_password(&self) -> &str {
        &self.agent.sudo_password
    }

    pub fn agent_decline_reason(&self) -> &str {
        &self.agent.decline_reason
    }

    pub fn agent_queued(&self) -> Option<&str> {
        self.agent.queued.get(self.agent_name()?).map(String::as_str)
    }

    /// Sends the message held while a run was going, once that run has ended.
    pub(in crate::app) fn send_queued(&mut self) {
        let Some(name) = self.agent_name().map(str::to_string) else {
            return;
        };
        let idle = self.agent.conversations.get(&name).is_some_and(|conversation| !conversation.running);
        if idle && let Some(text) = self.agent.queued.remove(&name) {
            self.send_to_agent(text);
        }
    }

    fn send_to_agent(&mut self, text: String) {
        if !self.agent_readiness().can_send() {
            return;
        }
        let Some((session, name)) = self.sessions.active().map(|session| (session.id, session.name.clone())) else {
            return;
        };
        let running = self.agent.conversations.get(&name).is_some_and(|conversation| conversation.running);
        if running && !text.is_empty() {
            // Held until the run ends, then sent as the next message.
            self.agent.queued.insert(name.clone(), text);
            self.agent.drafts.remove(&name);
            return;
        }
        let mode = self.agent_mode();
        let Some(agent) = self.agent.conversations.send(&name, session, &text) else {
            return;
        };
        if self.agent.drafts.get(&name).is_some_and(|draft| draft.text().trim() == text) {
            self.agent.drafts.remove(&name);
        }
        self.agent.shown = None;
        self.agent.saved = None;
        let model = self.agent.model_for.get(&name).cloned();
        self.core.send(Command::AgentSend { agent, session, text, mode, model });
    }
}

#[cfg(test)]
mod tests;

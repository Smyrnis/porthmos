use iced::widget::{checkbox, column, container, pick_list, row, text_input};
use iced::{Alignment, Element, Length};
use porthmos_core::i18n::label as tr;
use porthmos_core::{AgentMode, ModelInfo, ProviderId, ProviderKind, default_agent_model, i18n, policy_name};
use porthmos_ui::SANS;
use porthmos_ui::card::{card, heading};

use crate::app::{App, Message};
use crate::dialogs::Typed;
use crate::settings_view::{AgentPage, ModelList, RuleList, SettingsState};
use crate::view::agent::mode_label;
use crate::view::button::{Look, nav_item, remove_button, text_button};
use crate::view::spacing::{SM, XS};
use crate::view::text_fit::fit;
use crate::view::{bold_label, label, wrapped_label};

const MODEL_CELLS: usize = 60;
const SERVER_CELLS: usize = 40;
const RULE_CELLS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Checking,
    Missing,
    Saved,
    SessionOnly,
}

pub fn key_state_text(state: KeyState) -> String {
    match state {
        KeyState::Checking => tr("Checking\u{2026}"),
        KeyState::Missing => tr("No key"),
        KeyState::Saved => tr("Key saved"),
        KeyState::SessionOnly => tr("Kept for this session only"),
    }
}

pub fn provider_choice_label(provider: &ProviderId) -> String {
    match provider.kind() {
        ProviderKind::Anthropic => tr("Claude (Anthropic API)"),
        ProviderKind::OpenAi => tr("OpenAI (API)"),
        ProviderKind::ChatGpt => tr("OpenAI (ChatGPT account)"),
        ProviderKind::Copilot => "GitHub Copilot".to_string(),
        ProviderKind::Ollama => "Ollama".to_string(),
        ProviderKind::LmStudio => "LM Studio".to_string(),
        ProviderKind::LlamaCpp => "llama.cpp".to_string(),
        ProviderKind::Compatible => fit(provider.name().unwrap_or_default(), SERVER_CELLS),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatGptState {
    Checking,
    SignedOut,
    Waiting,
    SignedIn,
    SignedInSessionOnly,
    Failed(String),
}

pub fn chatgpt_state_text(state: &ChatGptState) -> String {
    match state {
        ChatGptState::Checking => tr("Checking"),
        ChatGptState::SignedOut => tr("Not signed in"),
        ChatGptState::Waiting => tr("Waiting for the browser"),
        ChatGptState::SignedIn => tr("Signed in. Using your ChatGPT plan"),
        ChatGptState::SignedInSessionOnly => tr("Signed in until Porthmos quits. Using your ChatGPT plan"),
        ChatGptState::Failed(reason) => reason.clone(),
    }
}

fn chatgpt_rows(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let state = app.chatgpt_state();
    let (title, press) = match state {
        ChatGptState::SignedIn | ChatGptState::SignedInSessionOnly => (tr("Sign out"), Message::ChatGptSignOutPressed),
        _ => (tr("Sign in with ChatGPT"), Message::ChatGptSignInPressed),
    };
    let press = (state != ChatGptState::Checking).then_some(press);
    let color = if matches!(state, ChatGptState::Failed(_)) { palette.err } else { palette.fg_dim };
    column![
        label(provider_choice_label(&ProviderKind::ChatGpt.into()), palette.fg),
        row![
            text_button(&title, press, Look::Normal, palette),
            text_button(&tr("Manage usage"), Some(Message::ChatGptUsagePressed), Look::Normal, palette),
        ]
        .spacing(SM),
        wrapped_label(chatgpt_state_text(&state), color),
    ]
    .spacing(SM)
    .into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopilotState {
    Checking,
    SignedOut,
    Confirming { bytes: u64 },
    Downloading { done: u64, total: u64 },
    Waiting { code: String },
    SignedIn,
    SignedInSessionOnly,
    Failed(String),
}

fn megabytes(bytes: u64) -> String {
    (bytes / 1_000_000).to_string()
}

pub fn copilot_state_text(state: &CopilotState) -> String {
    match state {
        CopilotState::Checking => tr("Checking"),
        CopilotState::SignedOut => tr("Not signed in"),
        CopilotState::Confirming { bytes } => {
            i18n::text_with("gui.settings.copilot_confirm", &[("size", &megabytes(*bytes))])
        }
        CopilotState::Downloading { done, total } => {
            let percent = (done * 100 / (*total).max(1)).to_string();
            i18n::text_with("gui.settings.copilot_downloading", &[("percent", &percent)])
        }
        CopilotState::Waiting { code } if code.is_empty() => tr("Checking"),
        CopilotState::Waiting { code } => i18n::text_with("gui.settings.copilot_code", &[("code", code)]),
        CopilotState::SignedIn => tr("Signed in. Using your Copilot plan"),
        CopilotState::SignedInSessionOnly => tr("Signed in until Porthmos quits. Using your Copilot plan"),
        CopilotState::Failed(reason) => reason.clone(),
    }
}

fn copilot_rows(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let state = app.copilot_state();
    let button = |title: &str, press, look| text_button(&tr(title), Some(press), look, palette);
    let actions = match &state {
        CopilotState::Checking => row![],
        CopilotState::SignedOut | CopilotState::Failed(_) => {
            row![button("Sign in with GitHub", Message::CopilotSignInPressed, Look::Primary)]
        }
        CopilotState::Confirming { .. } => row![
            button("Download and sign in", Message::CopilotDownloadConfirmed, Look::Primary),
            button("Cancel", Message::CopilotCancelPressed, Look::Normal),
            button("License", Message::CopilotLicensePressed, Look::Normal),
        ],
        CopilotState::Downloading { .. } => row![button("Cancel", Message::CopilotCancelPressed, Look::Normal)],
        CopilotState::Waiting { .. } => row![
            button("Copy code", Message::CopilotCodeCopied, Look::Primary),
            button("Open GitHub", Message::CopilotPagePressed, Look::Normal),
            button("Cancel", Message::CopilotCancelPressed, Look::Normal),
        ],
        CopilotState::SignedIn | CopilotState::SignedInSessionOnly => row![
            button("Sign out", Message::CopilotSignOutPressed, Look::Normal),
            button("Manage usage", Message::CopilotUsagePressed, Look::Normal),
            button("Authorized apps", Message::CopilotAppsPressed, Look::Normal),
        ],
    };
    let color = if matches!(state, CopilotState::Failed(_)) { palette.err } else { palette.fg_dim };
    let signed_in = matches!(state, CopilotState::SignedIn | CopilotState::SignedInSessionOnly);
    let mut rows = column![
        label(provider_choice_label(&ProviderKind::Copilot.into()), palette.fg),
        actions.spacing(SM),
        wrapped_label(copilot_state_text(&state), color),
    ]
    .spacing(SM);
    if signed_in {
        rows = rows.push(
            checkbox(app.copilot_remove_runtime())
                .label(tr("Signing out also removes the downloaded program"))
                .text_size(13.0)
                .on_toggle(Message::CopilotRemoveToggled)
                .style(crate::view::checkbox::style(palette)),
        );
    }
    rows.into()
}

pub fn model_placeholder(provider: ProviderKind) -> String {
    match default_agent_model(provider) {
        "" => tr("A model name is required"),
        model => model.to_string(),
    }
}

fn key_rows<'a>(app: &'a App, state: &'a SettingsState, provider: &ProviderId) -> Element<'a, Message> {
    let palette = app.palette();
    let server = provider.kind().is_server();
    let key_state = app.agent_key_state(provider);
    let typed = state.agent_key.as_str();
    let typing = provider.clone();
    let field = text_input("", typed)
        .secure(true)
        .style(crate::view::input::style(palette))
        .on_input(move |text| Message::SettingsAgentKeyTyped(typing.clone(), Typed::new(text)))
        .on_submit(Message::SettingsAgentKeySaved(provider.clone()))
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let save = (!typed.trim().is_empty()).then(|| Message::SettingsAgentKeySaved(provider.clone()));
    let removable = matches!(key_state, KeyState::Saved | KeyState::SessionOnly);
    let remove = removable.then(|| Message::SettingsAgentKeyRemoved(provider.clone()));
    let name = if server { tr("API key, if the server needs one") } else { tr("API key") };
    column![
        label(format!("{} \u{b7} {name}", provider_choice_label(provider)), palette.fg),
        row![
            field,
            text_button(&tr("Save"), save, Look::Normal, palette),
            text_button(&tr("Remove"), remove, Look::Normal, palette),
        ]
        .spacing(SM)
        .align_y(Alignment::Center),
        label(key_state_text(key_state), palette.fg_dim),
    ]
    .spacing(SM)
    .into()
}

fn endpoint_rows<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let field = |value: &str, placeholder: &str, typed: fn(String) -> Message| {
        text_input(placeholder, value)
            .style(crate::view::input::style(palette))
            .on_input(typed)
            .on_submit(Message::SettingsEndpointApplied)
            .size(porthmos_ui::text::BODY)
            .font(SANS)
    };
    let ticked = app.gui_settings().providers.get(&state.agent_viewed).is_some_and(|settings| settings.runs_here);
    let available = app.agent_tick_available();
    let tick = checkbox(ticked && available)
        .label(tr("Models run on this computer"))
        .text_size(13.0)
        .on_toggle_maybe(available.then_some(Message::SettingsEndpointRunsHere))
        .style(crate::view::checkbox::style(palette));
    let note = if available {
        tr("Tick this only if the models really run here. Connections marked for a local model require it")
    } else {
        tr("Only a server on this computer can be marked as running here")
    };
    let apply = text_button(&tr("Apply"), Some(Message::SettingsEndpointApplied), Look::Normal, palette);
    column![
        label(tr("Address"), palette.fg),
        field(&state.agent_address_text, "http://localhost:11434", Message::SettingsEndpointAddressTyped),
        label(tr("Context size in tokens"), palette.fg),
        row![field(&state.agent_context_text, "16384", Message::SettingsEndpointContextTyped), apply]
            .spacing(SM)
            .align_y(Alignment::Center),
        tick,
        wrapped_label(note, palette.fg_dim),
    ]
    .spacing(SM)
    .into()
}

fn add_server_rows<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let field = |value: &str, placeholder: &str, typed: fn(String) -> Message| {
        text_input(placeholder, value)
            .style(crate::view::input::style(palette))
            .on_input(typed)
            .on_submit(Message::SettingsServerAdded)
            .size(porthmos_ui::text::BODY)
            .font(SANS)
    };
    let add = text_button(&tr("Add server"), Some(Message::SettingsServerAdded), Look::Normal, palette);
    column![
        label(tr("OpenAI-compatible server"), palette.fg),
        row![
            field(&state.agent_server_name, &tr("Name"), Message::SettingsServerNameTyped)
                .width(Length::FillPortion(1)),
            field(&state.agent_server_address, "https://host/v1", Message::SettingsServerAddressTyped)
                .width(Length::FillPortion(2)),
            add,
        ]
        .spacing(SM)
        .align_y(Alignment::Center),
    ]
    .spacing(SM)
    .into()
}

pub fn server_state_text(list: Option<&ModelList>) -> String {
    match list {
        None => String::new(),
        Some(ModelList::Loading) => tr("Checking"),
        Some(ModelList::Ready(_)) => tr("Ready"),
        Some(ModelList::NeedsKey | ModelList::Failed(_)) => tr("Not reachable"),
    }
}

pub fn provider_state_text(provider: ProviderKind, key: KeyState, chatgpt: &ChatGptState) -> String {
    if provider == ProviderKind::Copilot {
        return match key {
            KeyState::Checking => tr("Checking"),
            KeyState::Missing => tr("Not signed in"),
            KeyState::Saved | KeyState::SessionOnly => tr("Signed in"),
        };
    }
    if provider != ProviderKind::ChatGpt {
        return key_state_text(key);
    }
    match chatgpt {
        ChatGptState::Checking => tr("Checking"),
        ChatGptState::SignedIn | ChatGptState::SignedInSessionOnly => tr("Signed in"),
        ChatGptState::Waiting => tr("Waiting for the browser"),
        ChatGptState::SignedOut | ChatGptState::Failed(_) => tr("Not signed in"),
    }
}

pub fn provider_row_text(provider: &ProviderId, state: &str, in_use: bool) -> String {
    let name = provider_choice_label(provider);
    let row = if state.is_empty() { name } else { format!("{name} \u{b7} {state}") };
    if in_use { format!("{row} \u{b7} {}", tr("In use")) } else { row }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    pub label: String,
}

impl std::fmt::Display for ModelChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.label)
    }
}

fn model_name(model: &ModelInfo, cells: usize) -> String {
    fit(model.display_name.as_deref().unwrap_or(&model.id), cells)
}

fn model_context(model: &ModelInfo) -> Option<String> {
    let size = model.context?;
    let size = match size / 1024 {
        0 => size.to_string(),
        thousands => format!("{thousands}K"),
    };
    Some(i18n::text_with("gui.agent.model_context", &[("size", &size)]))
}

fn model_warnings(model: &ModelInfo) -> impl Iterator<Item = String> {
    let remote = model.remote.then(|| tr("runs elsewhere"));
    let tools = (model.tools == Some(false)).then(|| tr("no tools"));
    [remote, tools].into_iter().flatten()
}

fn joined(parts: impl Iterator<Item = String>) -> String {
    parts.collect::<Vec<_>>().join(" \u{b7} ")
}

fn model_label(model: &ModelInfo, cells: usize) -> String {
    let name = std::iter::once(model_name(model, cells));
    joined(name.chain(model_context(model)).chain(model_warnings(model)))
}

pub fn warned_model_label(model: &ModelInfo, cells: usize) -> String {
    let name = std::iter::once(model_name(model, cells));
    joined(model_warnings(model).chain(name).chain(model_context(model)))
}

pub fn model_choices(models: &[ModelInfo]) -> Vec<ModelChoice> {
    models.iter().map(|model| ModelChoice { id: model.id.clone(), label: model_label(model, MODEL_CELLS) }).collect()
}

pub fn chosen_choice(choices: &[ModelChoice], active: bool, model: &str) -> Option<ModelChoice> {
    choices.iter().find(|choice| active && choice.id == model).cloned()
}

fn provider_list(app: &App, state: &SettingsState) -> Element<'static, Message> {
    let palette = app.palette();
    let chatgpt = app.chatgpt_state();
    let mut list = column![].spacing(XS);
    for provider in app.agent_provider_ids() {
        let status = match provider.kind().is_server() {
            true => server_state_text(app.agent_models(&provider)),
            false => provider_state_text(provider.kind(), app.agent_key_state(&provider), &chatgpt),
        };
        let title = provider_row_text(&provider, &status, provider == app.gui_settings().agent_provider);
        let look = if state.agent_viewed == provider { Look::Chosen } else { Look::Normal };
        let press = Some(Message::SettingsAgentProviderChosen(provider));
        list = list.push(text_button(&title, press, look, palette));
    }
    list.into()
}

fn model_list<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let refresh = Some(Message::SettingsAgentModelsRefreshed);
    let refresh = text_button(&tr("Refresh"), refresh, Look::Normal, palette);
    let shown: Element<'a, Message> = match app.agent_models(&state.agent_viewed) {
        None | Some(ModelList::Loading) => label(tr("Loading models\u{2026}"), palette.fg_dim).into(),
        Some(ModelList::NeedsKey) => {
            wrapped_label(tr("Set up this provider to list its models"), palette.fg_dim).into()
        }
        Some(ModelList::Failed(reason)) => wrapped_label(reason.clone(), palette.err).into(),
        Some(ModelList::Ready(models)) if models.is_empty() => label(tr("No models listed"), palette.fg_dim).into(),
        Some(ModelList::Ready(models)) => {
            let choices = model_choices(models);
            let active = state.agent_viewed == app.gui_settings().agent_provider;
            let chosen = chosen_choice(&choices, active, &app.agent_default_choice().model);
            pick_list(choices, chosen, |choice: ModelChoice| Message::SettingsAgentModelChosen(choice.id))
                .placeholder(tr("Choose a model"))
                .text_size(13.0)
                .width(Length::Fill)
                .style(crate::view::dropdown::style(palette))
                .menu_style(crate::view::dropdown::menu_style(palette))
                .into()
        }
    };
    row![iced::widget::container(shown).width(Length::Fill), refresh].spacing(SM).align_y(Alignment::Center).into()
}

fn rule_rows<'a>(app: &'a App, state: &'a SettingsState, list: RuleList) -> Element<'a, Message> {
    let palette = app.palette();
    let example = match list {
        RuleList::Allow | RuleList::PolicyAllow => "systemctl status *",
        RuleList::Deny | RuleList::PolicyDeny => "reboot",
        RuleList::NeverSend => "*.vault",
    };
    let typed = state.rule_text(list);
    let mut rows = column![].spacing(XS);
    for (index, rule) in app.listed(list).into_iter().flatten().enumerate() {
        let remove = remove_button(Message::SettingsRuleRemoved(list, index), tr("Remove"), palette);
        let shown = container(label(fit(&rule, RULE_CELLS), palette.fg_bright)).width(Length::Fill).clip(true);
        rows = rows.push(row![shown, remove].spacing(SM).align_y(Alignment::Center));
    }
    let input = text_input(example, typed)
        .style(crate::view::input::style(palette))
        .on_input(move |text| Message::SettingsRuleTyped(list, text))
        .on_submit(Message::SettingsRuleAdded(list))
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let add = (!typed.trim().is_empty()).then_some(Message::SettingsRuleAdded(list));
    let add = text_button(&tr("Add"), add, Look::Normal, palette);
    rows.push(row![input, add].spacing(SM).align_y(Alignment::Center)).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PolicyMode(AgentMode);

impl std::fmt::Display for PolicyMode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&mode_label(self.0))
    }
}

fn policy_rows<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let mut rows = column![
        label(tr("Agent policies"), palette.fg),
        wrapped_label(i18n::text("gui.settings.policies_help"), palette.fg_dim),
    ]
    .spacing(SM);
    for name in app.policy_names() {
        let selected = state.policy_viewed.as_ref() == Some(&name);
        let press = Message::SettingsPolicyChosen(name.clone());
        rows = rows.push(nav_item(&fit(&name, SERVER_CELLS), selected, press, palette));
    }
    let input = text_input(&tr("Name"), &state.policy_name_text)
        .style(crate::view::input::style(palette))
        .on_input(Message::SettingsPolicyNameTyped)
        .on_submit(Message::SettingsPolicyAdded)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let add = policy_name(&state.policy_name_text).map(|_| Message::SettingsPolicyAdded);
    let add = text_button(&tr("Add policy"), add, Look::Normal, palette);
    rows = rows.push(row![input, add].spacing(SM).align_y(Alignment::Center));
    let Some((name, policy)) = app.viewed_policy() else {
        return rows.into();
    };
    let modes = [AgentMode::ReadOnly, AgentMode::Ask, AgentMode::Auto, AgentMode::Allow].map(PolicyMode);
    let picker = pick_list(modes, Some(PolicyMode(policy.mode)), |picked: PolicyMode| {
        Message::SettingsPolicyModeChosen(picked.0)
    })
    .text_size(13.0)
    .style(crate::view::dropdown::style(palette))
    .menu_style(crate::view::dropdown::menu_style(palette));
    let remove = text_button(&tr("Remove policy"), Some(Message::SettingsPolicyRemoved), Look::Normal, palette);
    let heading = i18n::text_with("gui.settings.policy_heading", &[("name", &fit(name, SERVER_CELLS))]);
    rows.push(bold_label(heading, palette.fg_bright))
        .push(label(tr("Highest mode allowed"), palette.fg))
        .push(row![picker, remove].spacing(SM).align_y(Alignment::Center))
        .push(label(tr("Commands that run without asking"), palette.fg))
        .push(rule_rows(app, state, RuleList::PolicyAllow))
        .push(label(tr("Commands that are always refused"), palette.fg))
        .push(rule_rows(app, state, RuleList::PolicyDeny))
        .into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Scope(Option<String>);

impl std::fmt::Display for Scope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(name) => formatter.write_str(&fit(name, SERVER_CELLS)),
            None => formatter.write_str(&tr("All connections")),
        }
    }
}

fn never_send_rows<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let mut names: Vec<String> = app.manager().entries().iter().map(|entry| entry.name.clone()).collect();
    names.extend(app.gui_settings().redaction.hosts.keys().cloned());
    names.sort();
    names.dedup();
    let scopes: Vec<Scope> =
        std::iter::once(Scope(None)).chain(names.into_iter().map(|name| Scope(Some(name)))).collect();
    let chosen = Scope(state.never_send_host.clone());
    let picker = pick_list(scopes, Some(chosen), |picked: Scope| Message::SettingsNeverSendHost(picked.0))
        .text_size(13.0)
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette));
    column![
        label(tr("Files the agent never reads or sends"), palette.fg),
        wrapped_label(i18n::text("gui.settings.never_send_help"), palette.fg_dim),
        picker,
        rule_rows(app, state, RuleList::NeverSend),
    ]
    .spacing(SM)
    .into()
}

pub(super) fn section_view<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let viewed = &state.agent_viewed;
    let setup: Element<'a, Message> = match viewed.kind() {
        ProviderKind::ChatGpt => chatgpt_rows(app),
        ProviderKind::Copilot => copilot_rows(app),
        kind if kind.is_server() => {
            let mut rows = column![endpoint_rows(app, state), key_rows(app, state, viewed)].spacing(SM);
            if kind == ProviderKind::Compatible {
                let remove = Some(Message::SettingsServerRemoved);
                rows = rows.push(text_button(&tr("Remove server"), remove, Look::Normal, palette));
            }
            rows.into()
        }
        _ => key_rows(app, state, viewed),
    };
    let typed = text_input(&model_placeholder(viewed.kind()), &state.agent_model_text)
        .style(crate::view::input::style(palette))
        .on_input(Message::SettingsAgentModelTyped)
        .on_submit(Message::SettingsAgentModelApplied)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let apply = text_button(&tr("Use"), Some(Message::SettingsAgentModelApplied), Look::Normal, palette);
    let note = tr("Your messages and tool results are redacted, then sent to the provider you choose.");
    let body = match state.agent_page {
        AgentPage::Model => column![
            label(tr("Provider"), palette.fg),
            provider_list(app, state),
            setup,
            label(tr("Model"), palette.fg),
            model_list(app, state),
            label(tr("Or type a model name"), palette.fg),
            row![typed, apply].spacing(SM).align_y(Alignment::Center),
            add_server_rows(app, state),
            wrapped_label(note, palette.fg_dim),
        ],
        AgentPage::Rules => column![
            label(tr("Commands that run without asking"), palette.fg),
            wrapped_label(i18n::text("gui.settings.rules_allow_help"), palette.fg_dim),
            rule_rows(app, state, RuleList::Allow),
            label(tr("Commands that are always refused"), palette.fg),
            wrapped_label(i18n::text("gui.settings.rules_deny_help"), palette.fg_dim),
            rule_rows(app, state, RuleList::Deny),
        ],
        AgentPage::Policies => column![policy_rows(app, state)],
        AgentPage::Privacy => column![never_send_rows(app, state)],
    };
    card(heading(state.agent_page.title(), palette), Some(body.spacing(SM).into()), palette)
}

#[cfg(test)]
mod tests;

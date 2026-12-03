use iced::widget::{column, pick_list, row, text_input};
use iced::{Alignment, Element, Font, Length};
use porthmos_core::i18n::label as tr;
use porthmos_core::{ModelInfo, ProviderKind, default_agent_model};

use super::section;
use crate::app::{App, Message};
use crate::dialogs::Typed;
use crate::settings_view::{ModelList, PROVIDERS, SettingsState};
use crate::view::button::{Look, text_button};
use crate::view::spacing::{SM, XS};
use crate::view::text_fit::fit;
use crate::view::{label, wrapped_label};

const MODEL_CELLS: usize = 60;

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

pub fn provider_choice_label(provider: ProviderKind) -> String {
    match provider {
        ProviderKind::Anthropic => tr("Claude (Anthropic API)"),
        ProviderKind::OpenAi => tr("OpenAI (API)"),
        ProviderKind::ChatGpt => tr("OpenAI (ChatGPT account)"),
        ProviderKind::Ollama => "Ollama".to_string(),
        ProviderKind::LmStudio => "LM Studio".to_string(),
        ProviderKind::LlamaCpp => "llama.cpp".to_string(),
        ProviderKind::Compatible => tr("OpenAI-compatible server"),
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
        label(provider_choice_label(ProviderKind::ChatGpt), palette.fg),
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

pub fn model_placeholder(provider: ProviderKind) -> String {
    match default_agent_model(provider) {
        "" => tr("A model name is required"),
        model => model.to_string(),
    }
}

fn key_rows<'a>(app: &'a App, state: &'a SettingsState, provider: ProviderKind) -> Element<'a, Message> {
    let palette = app.palette();
    let key_state = app.agent_key_state(provider);
    let typed = state.agent_key(provider);
    let field = text_input("", typed)
        .secure(true)
        .style(crate::view::input::style(palette))
        .on_input(move |text| Message::SettingsAgentKeyTyped(provider, Typed::new(text)))
        .on_submit(Message::SettingsAgentKeySaved(provider))
        .size(13.0)
        .font(Font::DEFAULT);
    let save = (!typed.trim().is_empty()).then_some(Message::SettingsAgentKeySaved(provider));
    let remove = matches!(key_state, KeyState::Saved | KeyState::SessionOnly)
        .then_some(Message::SettingsAgentKeyRemoved(provider));
    column![
        label(format!("{} \u{b7} {}", provider_choice_label(provider), tr("API key")), palette.fg),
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

pub fn provider_state_text(provider: ProviderKind, key: KeyState, chatgpt: &ChatGptState) -> String {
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

pub fn provider_row_text(provider: ProviderKind, state: &str, in_use: bool) -> String {
    let row = format!("{} \u{b7} {state}", provider_choice_label(provider));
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

pub fn model_choices(models: &[ModelInfo]) -> Vec<ModelChoice> {
    models
        .iter()
        .map(|model| {
            let name = model.display_name.as_deref().unwrap_or(&model.id);
            ModelChoice { id: model.id.clone(), label: fit(name, MODEL_CELLS) }
        })
        .collect()
}

pub fn chosen_choice(choices: &[ModelChoice], active: bool, model: &str) -> Option<ModelChoice> {
    choices.iter().find(|choice| active && choice.id == model).cloned()
}

fn provider_list(app: &App, state: &SettingsState) -> Element<'static, Message> {
    let palette = app.palette();
    let chatgpt = app.chatgpt_state();
    let mut list = column![].spacing(XS);
    for provider in PROVIDERS {
        let status = provider_state_text(provider, app.agent_key_state(provider), &chatgpt);
        let title = provider_row_text(provider, &status, provider == app.agent_provider());
        let viewed = state.agent_viewed.kind() == provider;
        let look = if viewed { Look::Chosen } else { Look::Normal };
        let press = Some(Message::SettingsAgentProviderChosen(provider.into()));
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
            let chosen = chosen_choice(&choices, active, &app.agent_chosen().model);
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

pub(super) fn section_view<'a>(app: &'a App, state: &'a SettingsState) -> Element<'a, Message> {
    let palette = app.palette();
    let viewed = state.agent_viewed.kind();
    let sign_in = match viewed {
        ProviderKind::ChatGpt => chatgpt_rows(app),
        _ => key_rows(app, state, viewed),
    };
    let typed = text_input(&model_placeholder(viewed), &state.agent_model_text)
        .style(crate::view::input::style(palette))
        .on_input(Message::SettingsAgentModelTyped)
        .on_submit(Message::SettingsAgentModelApplied)
        .size(13.0)
        .font(Font::DEFAULT);
    let apply = text_button(&tr("Use"), Some(Message::SettingsAgentModelApplied), Look::Normal, palette);
    let note = tr("Your messages and tool results are redacted, then sent to the provider you choose.");
    column![
        section(&tr("Agent"), palette),
        label(tr("Provider"), palette.fg),
        provider_list(app, state),
        sign_in,
        label(tr("Model"), palette.fg),
        model_list(app, state),
        label(tr("Or type a model name"), palette.fg),
        row![typed, apply].spacing(SM).align_y(Alignment::Center),
        wrapped_label(note, palette.fg_dim),
    ]
    .spacing(SM)
    .into()
}

#[cfg(test)]
mod tests;

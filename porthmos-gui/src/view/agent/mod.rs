use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use porthmos_ui::{SANS, code_mono};
use std::collections::BTreeMap;
use std::ops::Range;

use chrono::Local;

use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Binding, KeyPress, Status};
use iced::widget::{button, column, container, pick_list, row, scrollable, space, text_editor, text_input, tooltip};
use iced::{Border, Element, Font, Length, Padding, alignment};
use porthmos_core::i18n::label as tr;
use porthmos_core::profiles::ConnectionEntry;
use porthmos_core::{
    AgentMode, Approval, ApprovalAsk, EnvironmentTier, FailureKind, ProviderId, ProviderKind, i18n, stricter,
};

use super::button::{
    Look, close_button, compact_button, compact_toggle, flat, hinted, hinted_unless, remove_button, round_button,
    text_button,
};
use super::file_list::TEXT_SIZE;
use super::format;
use super::spacing::{MD, SM, XS};
use super::text_fit::{fit, multiline};
use super::{bold_label, filled, hairline_across, label, radius, wrapped_label};
use crate::agent::{Card, Conversation, Entry, Notice, ToolRow, ToolStatus};
use crate::app::{App, Message, PanelModel, SavedList};
use crate::geometry::{DRAWER_HEADER_HEIGHT, HAIRLINE, ROW_HEIGHT};
use crate::sessions::Session;
use crate::settings_view::DateFormat;
use crate::shortcuts;
use crate::theme::Palette;

pub mod card;
mod markdown;

const COMPOSER_MIN_HEIGHT: f32 = 52.0;
const COMPOSER_MAX_HEIGHT: f32 = 128.0;
const TOOL_SUMMARY_CELLS: usize = 34;
const END_SLACK: f32 = 1.0;
const SAVED_TITLE_CELLS: usize = 34;
const POLICY_CELLS: usize = 24;
const HEADER_NAME_CELLS: usize = 18;
const QUEUED_CELLS: usize = 30;
const MODEL_CELLS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    NoConnection,
    NoTools,
    CloudBlocked,
    UnknownConnection,
    Production,
}

impl Readiness {
    pub fn can_send(self) -> bool {
        matches!(self, Readiness::Ready | Readiness::Production)
    }

    pub fn reason(self) -> Option<String> {
        let key = match self {
            Readiness::Ready => return None,
            Readiness::NoConnection => "gui.agent.no_connection",
            Readiness::NoTools => "gui.agent.no_tools",
            Readiness::CloudBlocked => "gui.agent.cloud_blocked",
            Readiness::UnknownConnection => "gui.agent.unknown_connection",
            Readiness::Production => "gui.agent.production",
        };
        Some(i18n::text(key))
    }
}

pub fn readiness(session: Option<&Session>, entry: Option<&ConnectionEntry>, local_model: bool) -> Readiness {
    let Some(session) = session else {
        return Readiness::NoConnection;
    };
    if !session.can_exec {
        return Readiness::NoTools;
    }
    let Some(entry) = entry else {
        return Readiness::UnknownConnection;
    };
    if entry.local_model_only && !local_model {
        return Readiness::CloudBlocked;
    }
    match entry.environment.as_deref().map(str::trim).filter(|label| !label.is_empty()) {
        Some(label)
            if !matches!(EnvironmentTier::parse(label), Some(EnvironmentTier::Dev | EnvironmentTier::Staging)) =>
        {
            Readiness::Production
        }
        _ => Readiness::Ready,
    }
}

pub fn composer_binding(press: KeyPress) -> Option<Binding<Message>> {
    if !matches!(press.status, Status::Focused { .. }) {
        return None;
    }
    let modifiers = press.modifiers;
    match press.modified_key.as_ref() {
        Key::Named(Named::Enter) if modifiers.is_empty() => return Some(Binding::Custom(Message::AgentSendPressed)),
        Key::Named(Named::Enter) if modifiers == Modifiers::SHIFT => return Some(Binding::Enter),
        Key::Named(Named::Escape) => {
            let left = vec![Binding::Custom(Message::AgentComposerEscaped), Binding::Unfocus];
            return Some(Binding::Sequence(left));
        }
        _ => {}
    }
    if let Some(typed) = press.text.as_deref().and_then(|text| text.chars().find(|c| !c.is_control()))
        && modifiers.control()
        && modifiers.alt()
    {
        return Some(Binding::Insert(typed));
    }
    let key = shortcuts::latinized(press.key.clone(), press.physical_key, modifiers);
    let forwarded = Binding::Custom(Message::AgentComposerKey(shortcuts::KeyPress {
        key: key.clone(),
        modified_key: press.modified_key.clone(),
        modifiers,
        text: press.text.as_deref().map(str::to_string),
    }));
    if let Key::Character(letter) = key.as_ref()
        && (modifiers.control() || modifiers.logo())
        && !(modifiers == Modifiers::COMMAND && matches!(letter, "c" | "x" | "v" | "a"))
    {
        return Some(forwarded);
    }
    Binding::from_key_press(press).or(Some(forwarded))
}

pub fn status_text(status: ToolStatus) -> String {
    let key = match status {
        ToolStatus::Running => "gui.agent.status.running",
        ToolStatus::Waiting => "gui.agent.status.waiting",
        ToolStatus::Done { truncated: false } => "gui.agent.status.done",
        ToolStatus::Done { truncated: true } => "gui.agent.status.cut",
        ToolStatus::Withheld | ToolStatus::Failed(FailureKind::Withheld) => "gui.agent.status.withheld",
        ToolStatus::Failed(FailureKind::Declined) => "gui.agent.status.declined",
        ToolStatus::Failed(FailureKind::Denied) => "gui.agent.status.denied",
        ToolStatus::Failed(FailureKind::TimedOut) => "gui.agent.status.timed_out",
        ToolStatus::Failed(FailureKind::OutcomeUnknown) => "gui.agent.status.unknown",
        ToolStatus::Failed(FailureKind::NotRun) => "gui.agent.status.not_run",
        ToolStatus::Failed(FailureKind::Cancelled) | ToolStatus::Stopped => "gui.agent.status.stopped",
        ToolStatus::Failed(_) => "gui.agent.status.failed",
    };
    i18n::text(key)
}

/// The provider, with the model that answered when the provider chose it.
pub fn answering(provider: &ProviderId, model: Option<&str>) -> String {
    let name = provider_label(provider);
    // A conversation remembers the model after the provider changes.
    match model.filter(|_| provider.kind() == ProviderKind::Copilot) {
        Some(model) => format!("{name} \u{b7} {}", fit(model, MODEL_CELLS)),
        None => name,
    }
}

pub fn provider_label(provider: &ProviderId) -> String {
    match provider.kind() {
        ProviderKind::Ollama => "Ollama".to_string(),
        ProviderKind::LmStudio => "LM Studio".to_string(),
        ProviderKind::LlamaCpp => "llama.cpp".to_string(),
        ProviderKind::Compatible => fit(provider.name().unwrap_or_default(), TOOL_SUMMARY_CELLS),
        ProviderKind::Anthropic => "Claude".to_string(),
        ProviderKind::OpenAi => "OpenAI".to_string(),
        ProviderKind::ChatGpt => "ChatGPT".to_string(),
        ProviderKind::Copilot => "GitHub Copilot".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Message(usize),
    Steps(Range<usize>),
}

pub fn grouped(entries: &[Entry]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match (entry, blocks.last_mut()) {
            (Entry::Tool(_), Some(Block::Steps(range))) => range.end = index + 1,
            (Entry::Tool(_), _) => blocks.push(Block::Steps(index..index + 1)),
            _ => blocks.push(Block::Message(index)),
        }
    }
    blocks
}

pub fn shown_status(row: &ToolRow, card: Option<&Card>) -> ToolStatus {
    let matches =
        |tool: &str, command: &str| tool == row.name && row.command.as_deref().is_none_or(|own| own == command);
    let asked = card.is_some_and(|card| {
        let head = match &card.approval.ask {
            ApprovalAsk::Run { command, .. } => matches(&card.approval.tool, command.as_str()),
            ApprovalAsk::Send { .. } => false,
        };
        head || card.approval.queued.iter().any(|(tool, command)| matches(tool, command))
    });
    match row.status {
        ToolStatus::Running if asked => ToolStatus::Waiting,
        // A command that ran but exited with an error did not do what was asked.
        ToolStatus::Done { .. } if row.exit.is_some_and(|exit| exit != 0) => ToolStatus::Failed(FailureKind::Failed),
        status => status,
    }
}

pub fn steps_open(rows: &[&ToolRow], card: Option<&Card>, toggled: bool) -> bool {
    toggled || rows.iter().any(|row| shown_status(row, card) == ToolStatus::Waiting)
}

pub fn steps_title(rows: &[&ToolRow], card: Option<&Card>) -> String {
    let statuses: Vec<ToolStatus> = rows.iter().map(|row| shown_status(row, card)).collect();
    let busy = statuses.iter().find(|status| matches!(status, ToolStatus::Running | ToolStatus::Waiting));
    let odd = statuses.iter().find(|status| !matches!(status, ToolStatus::Done { .. }));
    let truncated = statuses.contains(&ToolStatus::Done { truncated: true });
    let ended = *busy.or(odd).unwrap_or(&ToolStatus::Done { truncated });
    let mut parts = vec![i18n::plural("gui.agent.steps", rows.len())];
    let commands = rows.iter().filter(|row| row.command.is_some()).count();
    if commands > 0 {
        parts.push(i18n::plural("gui.agent.commands", commands));
    }
    parts.push(status_text(ended));
    parts.join(" \u{b7} ")
}

pub fn suggestions() -> [String; 3] {
    ["gui.agent.suggest.slow", "gui.agent.suggest.disk", "gui.agent.suggest.services"].map(i18n::text)
}

pub fn panel(app: &App) -> Option<Element<'_, Message>> {
    let width = app.frame().agent;
    if width == 0.0 {
        return None;
    }
    let palette = app.palette();
    let readiness = app.agent_readiness();
    let conversation = app.agent_name().and_then(|name| app.agent_conversations().get(name));
    let card = conversation.and_then(|conversation| conversation.card.as_ref());
    let mut about = column![];
    if let Some(warning) = app.agent_mode_warning() {
        about = about.push(container(wrapped_label(warning, palette.err)).padding([XS, SM]));
    }
    if card.is_none() {
        let model = conversation.and_then(|conversation| conversation.model.as_deref());
        let provider = answering(&app.agent_chosen().provider, model);
        let sent_to = i18n::text_with("gui.agent.sent_to", &[("provider", &provider)]);
        let mut disclosure = row![container(wrapped_label(sent_to, palette.fg_dim)).width(Length::Fill)].spacing(SM);
        if app.agent_provider() == ProviderKind::ChatGpt {
            let manage = compact_button(&tr("Manage usage"), Some(Message::ChatGptUsagePressed), palette);
            disclosure = disclosure.push(manage);
        }
        if app.agent_provider() == ProviderKind::Copilot {
            let manage = compact_button(&tr("Manage usage"), Some(Message::CopilotUsagePressed), palette);
            disclosure = disclosure.push(manage);
        }
        about = about.push(container(disclosure).padding([XS, SM])).push(hairline_across(palette));
        if let Some(reason) = readiness.reason() {
            about = about.push(container(wrapped_label(reason, palette.fg_muted)).padding(SM));
        }
    }
    let mut tokens = column![];
    if let Some((input, output)) = conversation.and_then(|conversation| conversation.usage)
        && card.is_none()
    {
        let mut counts =
            i18n::text_with("gui.agent.tokens", &[("input", &input.to_string()), ("output", &output.to_string())]);
        if let Some(percent) = conversation.and_then(|conversation| context_percent(input, conversation.limit)) {
            counts.push_str(&i18n::text_with("gui.agent.context_used", &[("percent", &percent.to_string())]));
        }
        tokens = tokens.push(container(label(counts, palette.fg_dim)).padding([XS, SM]));
    }
    if let Some(waiting) = app.agent_queued() {
        let line = i18n::text_with("gui.agent.queued", &[("text", &fit(waiting, QUEUED_CELLS))]);
        tokens = tokens.push(container(label(line, palette.fg_muted)).padding([XS, SM]));
    }
    let mut asking = column![];
    if let Some(shown) = card {
        let raised = container(card::view(
            shown,
            app.agent_decline_reason(),
            app.agent_sudo_password(),
            app.window_size().height,
            palette,
        ))
        .width(Length::Fill)
        .style(boxed(palette.surface, palette.line_strong));
        asking = asking.push(container(raised).padding([XS, SM]));
    }
    let content = column![
        header(app, conversation),
        about,
        match app.agent_saved() {
            Some(saved) => saved_list(palette, saved, app.gui_settings().date_format),
            None => stream(palette, conversation, readiness.can_send()),
        },
        tokens,
        asking,
        composer(app, readiness.can_send(), conversation.is_some_and(|conversation| conversation.running)),
    ];
    let framed = container(content).padding(HAIRLINE).width(Length::Fixed(width)).height(Length::Fill);
    Some(framed.style(crate::view::panel_frame(palette)).into())
}

pub(super) fn boxed<'a>(fill: iced::Color, edge: iced::Color) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    let border = Border { color: edge, width: HAIRLINE, radius: radius::CONTROL.into() };
    move |_| container::Style { background: Some(fill.into()), border, ..container::Style::default() }
}

/// How much of the model's context the last turn filled, or None when the limit is not known.
pub fn context_percent(used: u64, limit: u64) -> Option<u64> {
    (limit > 0).then(|| (used * 100 / limit).min(100))
}

fn selector(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let chosen = app.agent_chosen();
    if !app.agent_selector_enabled() {
        return label(chosen.to_string(), palette.fg_dim).into();
    }
    pick_list(app.agent_selector_options(), Some(chosen), |picked: PanelModel| {
        Message::AgentModelPicked(picked.provider, picked.model)
    })
    .on_open(Message::AgentSelectorOpened)
    .text_size(13.0)
    .width(Length::Fill)
    .style(crate::view::dropdown::style(palette))
    .menu_style(crate::view::dropdown::menu_style(palette))
    .into()
}

pub fn mode_label(mode: AgentMode) -> String {
    i18n::text(match mode {
        AgentMode::ReadOnly => "gui.agent.mode.read_only",
        AgentMode::Ask => "gui.agent.mode.ask",
        AgentMode::Auto => "gui.agent.mode.auto",
        AgentMode::Allow => "gui.agent.mode.allow",
    })
}

pub fn mode_hint(mode: AgentMode) -> String {
    i18n::text(match mode {
        AgentMode::ReadOnly => "gui.agent.mode.read_only_hint",
        AgentMode::Ask => "gui.agent.mode.ask_hint",
        AgentMode::Auto => "gui.agent.mode.auto_hint",
        AgentMode::Allow => "gui.agent.mode.allow_hint",
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ModeChoice(AgentMode);

impl std::fmt::Display for ModeChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&mode_label(self.0))
    }
}

fn mode_selector(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let chosen = app.agent_mode();
    let policy = app.agent_policy().map(|name| {
        let key = if app.gui_settings().policies.contains_key(name) {
            "gui.agent.policy.named"
        } else {
            "gui.agent.policy.missing"
        };
        label(i18n::text_with(key, &[("name", &fit(name, POLICY_CELLS))]), palette.fg_muted)
    });
    let selector: Element<'_, Message> = if app.agent_mode_selectable() {
        let ceiling = app.agent_mode_ceiling();
        let choices: Vec<ModeChoice> = [AgentMode::ReadOnly, AgentMode::Ask, AgentMode::Auto, AgentMode::Allow]
            .into_iter()
            .filter(|mode| stricter(*mode, ceiling) == *mode)
            .map(ModeChoice)
            .collect();
        pick_list(choices, Some(ModeChoice(chosen)), |picked: ModeChoice| Message::AgentModePicked(picked.0))
            .text_size(13.0)
            .on_open(Message::AgentModeMenu(true))
            .on_close(Message::AgentModeMenu(false))
            .style(crate::view::dropdown::style(palette))
            .menu_style(crate::view::dropdown::menu_style(palette))
            .into()
    } else {
        label(mode_label(chosen), palette.fg_muted).into()
    };
    let described =
        hinted_unless(selector, mode_hint(chosen), tooltip::Position::Top, app.agent_mode_menu_open(), palette);
    row![described].push(policy).spacing(SM).align_y(alignment::Vertical::Center).into()
}

fn header<'a>(app: &'a App, conversation: Option<&'a Conversation>) -> Element<'a, Message> {
    let palette = app.palette();
    let can_reset = conversation.is_some_and(|conversation| !conversation.running);
    let new_chat = compact_button(&tr("New chat"), can_reset.then_some(Message::AgentNewChatPressed), palette);
    let listable = app.agent_name().is_some() && conversation.is_none_or(|conversation| !conversation.running);
    let press = listable.then_some(Message::AgentSavedPressed);
    let saved = compact_toggle(&tr("Saved"), press, app.agent_saved().is_some(), palette);
    let close = close_button(Message::AgentToggled, tr("Close the agent panel"), palette);
    let title = bold_label(tr("Agent"), palette.fg_bright);
    let server = app.agent_name().map(|name| {
        let color = if app.agent_readiness() == Readiness::Production { palette.err } else { palette.fg_muted };
        Element::from(label(format!("\u{b7} {}", fit(name, HEADER_NAME_CELLS)), color))
    });
    let line = row![title]
        .extend(server)
        .push(space().width(Length::Fill))
        .push(saved)
        .push(new_chat)
        .push(close)
        .spacing(SM)
        .align_y(alignment::Vertical::Center);
    container(line)
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(DRAWER_HEADER_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

fn saved_list<'a>(palette: &Palette, saved: &SavedList, date: DateFormat) -> Element<'a, Message> {
    let room = Padding { right: MD, ..Padding::from(SM) };
    let heading = bold_label(tr("Saved conversations"), palette.fg_bright);
    let mut shown = column![heading, wrapped_label(i18n::text("gui.agent.saved_note"), palette.fg_dim)]
        .spacing(SM)
        .padding(room)
        .width(Length::Fill);
    if saved.list.as_ref().is_some_and(Vec::is_empty) {
        let start = Some(Message::AgentNewChatPressed);
        shown = shown.push(wrapped_label(i18n::text("gui.agent.saved_empty"), palette.fg_muted)).push(text_button(
            &tr("New chat"),
            start,
            Look::Primary,
            palette,
        ));
    }
    if saved.list.as_ref().is_some_and(|list| list.len() > 1) {
        let search = text_input(&tr("Search saved conversations"), &saved.filter)
            .style(crate::view::input::style(palette))
            .on_input(Message::AgentSavedFilterTyped)
            .size(porthmos_ui::text::BODY)
            .font(SANS);
        shown = shown.push(search);
    }
    for info in saved.shown() {
        let when = format::when(date, u64::try_from(info.updated.timestamp()).ok(), &Local);
        let body = column![label(fit(&info.title, SAVED_TITLE_CELLS), palette.fg), label(when, palette.fg_dim)];
        let open = button(container(body).center_y(Length::Fill).clip(true))
            .padding([0.0, SM])
            .width(Length::Fill)
            .height(Length::Fixed(ROW_HEIGHT * 2.0))
            .on_press(Message::AgentSavedChosen(info.id.clone()))
            .style(flat(palette, palette.fg, true));
        let delete =
            remove_button(Message::AgentSavedDeletePressed(info.id.clone()), tr("Delete conversation"), palette);
        let rename = compact_button(&tr("Rename"), Some(Message::AgentSavedRenamePressed(info.id.clone())), palette);
        let line = match &saved.renaming {
            Some((id, typed)) if *id == info.id => {
                let input = text_input(&tr("Name"), typed)
                    .style(crate::view::input::style(palette))
                    .on_input(Message::AgentSavedRenameTyped)
                    .on_submit(Message::AgentSavedRenameSubmitted)
                    .size(porthmos_ui::text::BODY)
                    .font(SANS);
                let save = compact_button(&tr("Save"), Some(Message::AgentSavedRenameSubmitted), palette);
                row![input, save].spacing(XS).align_y(alignment::Vertical::Center)
            }
            _ => row![open, rename, delete].spacing(XS).align_y(alignment::Vertical::Center),
        };
        shown = shown.push(line);
    }
    scrollable(shown).height(Length::Fill).style(crate::view::scroll::style(palette)).into()
}

fn stream<'a>(palette: &Palette, conversation: Option<&'a Conversation>, asks: bool) -> Element<'a, Message> {
    let entries = conversation.map_or(&[][..], |conversation| &conversation.entries);
    let room = Padding { right: MD, ..Padding::from(SM) };
    let mut shown = column![].spacing(SM).padding(room).width(Length::Fill);
    if entries.is_empty() && asks {
        for question in suggestions() {
            let press = Message::AgentSuggestionChosen(question.clone());
            let body = wrapped_label(question, palette.fg);
            let offer =
                button(body).padding(SM).width(Length::Fill).on_press(press).style(flat(palette, palette.fg, true));
            shown = shown.push(container(offer).width(Length::Fill).style(boxed(palette.bg, palette.line)));
        }
    }
    for part in grouped(entries) {
        shown = shown.push(match part {
            Block::Message(index) => {
                // A line said between tool steps is narration, not an answer worth copying.
                let interim = matches!(entries.get(index + 1), Some(Entry::Tool(_)));
                message(palette, index, &entries[index], interim)
            }
            Block::Steps(range) => steps(palette, conversation, range),
        });
    }
    scrollable(shown)
        .id(App::agent_stream_id())
        .on_scroll(|viewport| Message::AgentScrolled { at_end: viewport.absolute_offset_reversed().y <= END_SLACK })
        .height(Length::Fill)
        .style(crate::view::scroll::style(palette))
        .into()
}

fn message<'a>(palette: &Palette, index: usize, entry: &'a Entry, interim: bool) -> Element<'a, Message> {
    match entry {
        Entry::User(text) => container(block(text, palette.fg_bright, SANS))
            .padding(SM)
            .width(Length::Fill)
            .style(boxed(palette.surface, palette.surface))
            .into(),
        Entry::Answer(text) if interim => markdown::view(text, palette),
        Entry::Answer(text) => column![markdown::view(text, palette), copy_button(index, palette)].spacing(XS).into(),
        Entry::Tool(row) => tool(palette, index, row, row.status),
        Entry::Notice(notice) => notice_line(palette, notice),
        Entry::Divider => {
            column![hairline_across(palette), label(tr("New conversation"), palette.fg_dim)].spacing(XS).into()
        }
    }
}

fn steps<'a>(palette: &Palette, conversation: Option<&'a Conversation>, range: Range<usize>) -> Element<'a, Message> {
    let Some(conversation) = conversation else {
        return space().into();
    };
    let card = conversation.card.as_ref();
    let first = range.start;
    let rows: Vec<(usize, &ToolRow)> = range
        .filter_map(|index| match &conversation.entries[index] {
            Entry::Tool(row) => Some((index, row)),
            _ => None,
        })
        .collect();
    let all: Vec<&ToolRow> = rows.iter().map(|(_, row)| *row).collect();
    let toggled = all.first().is_some_and(|row| conversation.steps_toggled(&row.id));
    let open = steps_open(&all, card, toggled);
    let marker = if open { "▾" } else { "▸" };
    let title = wrapped_label(steps_title(&all, card), palette.fg_muted);
    let head = button(row![label(marker, palette.fg_muted), title].spacing(XS))
        .padding(SM)
        .width(Length::Fill)
        .style(flat(palette, palette.fg, true))
        .on_press(Message::AgentStepsToggled(first));
    let mut shown = column![head];
    if open {
        for (index, row) in rows {
            shown = shown
                .push(hairline_across(palette))
                .push(container(tool(palette, index, row, shown_status(row, card))).padding([XS, SM]));
        }
    }
    container(shown).padding(HAIRLINE).width(Length::Fill).style(boxed(palette.bg, palette.line)).into()
}

fn block<'a>(content: &str, color: iced::Color, font: Font) -> Element<'a, Message> {
    wrapped_label(multiline(content), color).font(font).wrapping(Wrapping::WordOrGlyph).into()
}

fn copy_button<'a>(index: usize, palette: &Palette) -> Element<'a, Message> {
    compact_button(&tr("Copy"), Some(Message::AgentCopyPressed(index)), palette)
}

pub fn command_text(entry: &ToolRow) -> Option<String> {
    entry.command.as_deref().map(card::shown_command)
}

pub fn command_detail(entry: &ToolRow) -> Option<String> {
    let approval = entry.approval.map(|approval| {
        i18n::text(match approval {
            Approval::Owner => "gui.agent.row.by_owner",
            Approval::Remembered => "gui.agent.row.by_remembered",
            Approval::AllowMode => "gui.agent.row.by_allow",
            Approval::Rule => "gui.agent.row.by_rule",
        })
    });
    let exit = entry.exit.map(|exit| i18n::text_with("gui.agent.row.exit", &[("status", &exit.to_string())]));
    let parts: Vec<String> = approval.into_iter().chain(exit).collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// "read_file" with {"path":"/etc/hosts"} reads as "Read file /etc/hosts".
pub fn step_label(name: &str, arguments: &str) -> String {
    let mut words = name.replace('_', " ");
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let values = serde_json::from_str::<serde_json::Value>(arguments)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .map(|fields| {
            // By key name: a dependency keeps JSON objects in the order the model wrote them.
            BTreeMap::from_iter(fields)
                .values()
                .filter_map(|value| match value {
                    serde_json::Value::String(text) if !text.is_empty() && text.len() <= 60 => Some(text.clone()),
                    serde_json::Value::Number(number) => Some(number.to_string()),
                    _ => None,
                })
                .take(2)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if values.is_empty() { words } else { format!("{words} {}", values.join(" ")) }
}

fn tool<'a>(palette: &Palette, index: usize, entry: &ToolRow, status: ToolStatus) -> Element<'a, Message> {
    let marker = if entry.expanded { "▾" } else { "▸" };
    let command = command_text(entry);
    let summary = match command {
        Some(_) => i18n::text("gui.agent.row.command"),
        None => fit(&step_label(&entry.name, &entry.arguments), TOOL_SUMMARY_CELLS),
    };
    let line = row![
        label(marker, palette.fg_muted),
        container(label(summary, palette.fg)).width(Length::Fill).clip(true),
        label(status_text(status), palette.fg_muted),
    ]
    .spacing(XS);
    let head = button(line)
        .padding([XS, 0.0])
        .width(Length::Fill)
        .style(flat(palette, palette.fg, true))
        .on_press(Message::AgentRowToggled(entry.id.clone()));
    let mut shown = column![head].spacing(XS);
    if let Some(command) = &command {
        shown = shown.push(block(command, palette.fg, code_mono()));
        if let Some(detail) = command_detail(entry) {
            shown = shown.push(label(detail, palette.fg_muted));
        }
    }
    if entry.expanded {
        if command.is_none() {
            let arguments = format!("{} {}", entry.name, entry.arguments);
            shown = shown.push(block(&arguments, palette.fg_muted, code_mono()));
        }
        if let Some(reason) = &entry.reason {
            shown = shown.push(block(reason, palette.err, SANS));
        }
        if let Some(output) = &entry.output {
            let output = container(block(output.as_str(), palette.fg, code_mono()))
                .padding(SM)
                .width(Length::Fill)
                .style(filled(palette.surface));
            shown = shown.push(output).push(copy_button(index, palette));
        }
    }
    shown.into()
}

fn notice_line<'a>(palette: &Palette, notice: &Notice) -> Element<'a, Message> {
    let color = if notice.is_error { palette.err } else { palette.fg_muted };
    let mut shown = column![block(&notice.text, color, SANS)].spacing(XS);
    if notice.open_settings {
        shown = shown.push(text_button(&tr("Open Settings"), Some(Message::AgentOpenSettings), Look::Primary, palette));
    }
    if notice.can_continue {
        shown = shown.push(text_button(&tr("Continue"), Some(Message::AgentContinuePressed), Look::Normal, palette));
    }
    shown.into()
}

fn composer(app: &App, asks: bool, running: bool) -> Element<'_, Message> {
    let palette = app.palette();
    let style = *palette;
    let draft = app.agent_draft();
    let mut card = column![].spacing(XS);
    let mut pickers = row![mode_selector(app), space().width(Length::Fill)].align_y(alignment::Vertical::Center);
    if asks {
        let editor = text_editor(draft)
            .id(App::agent_composer_id())
            .placeholder(tr("Ask about this server"))
            .on_action(Message::AgentComposer)
            .key_binding(composer_binding)
            .size(TEXT_SIZE)
            .font(SANS)
            .min_height(COMPOSER_MIN_HEIGHT)
            .max_height(COMPOSER_MAX_HEIGHT)
            .style(move |_, status| {
                let mut face = super::input::editor_face(&style, status);
                if !matches!(status, Status::Focused { .. }) {
                    face.border.width = 0.0;
                }
                face.border.radius = radius::CONTROL.into();
                face
            });
        card = card.push(editor);
    }
    card = card.push(container(selector(app)).width(Length::Fill).clip(true));
    if asks {
        let (glyph, press, hint) = if running {
            ("\u{25a0}", Some(Message::AgentStopPressed), tr("Stop"))
        } else {
            let press = (!draft.text().trim().is_empty()).then_some(Message::AgentSendPressed);
            ("\u{2191}", press, tr("Send"))
        };
        let action = round_button(glyph, press, palette);
        pickers = pickers.push(hinted(action, hint, tooltip::Position::Left, palette));
    }
    let framed = container(card.push(pickers))
        .padding(SM)
        .width(Length::Fill)
        .style(boxed(palette.surface, palette.line_strong));
    container(framed).padding(SM).into()
}

#[cfg(test)]
mod tests;

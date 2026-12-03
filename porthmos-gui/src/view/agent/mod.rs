use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Binding, KeyPress, Status};
use iced::widget::{button, column, container, pick_list, row, scrollable, space, text_editor, tooltip};
use iced::{Element, Font, Length, alignment};
use porthmos_core::i18n::label as tr;
use porthmos_core::profiles::ConnectionEntry;
use porthmos_core::{AgentMode, Approval, EnvironmentTier, FailureKind, ProviderId, ProviderKind, i18n};

use super::button::{Look, compact_button, flat, hinted, text_button};
use super::file_list::TEXT_SIZE;
use super::spacing::{SM, XS};
use super::text_fit::{fit, multiline};
use super::{bold_label, filled, hairline_across, label, wrapped_label};
use crate::agent::{Conversation, Entry, Notice, ToolRow, ToolStatus};
use crate::app::{App, Message, PanelModel};
use crate::geometry::{DRAWER_HEADER_HEIGHT, HAIRLINE};
use crate::sessions::Session;
use crate::shortcuts;
use crate::theme::Palette;

pub mod card;

const COMPOSER_MIN_HEIGHT: f32 = 52.0;
const COMPOSER_MAX_HEIGHT: f32 = 128.0;
const TOOL_SUMMARY_CELLS: usize = 34;
const END_SLACK: f32 = 1.0;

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
        ToolStatus::Failed(FailureKind::Declined | FailureKind::Denied) => "gui.agent.status.declined",
        ToolStatus::Failed(FailureKind::TimedOut) => "gui.agent.status.timed_out",
        ToolStatus::Failed(FailureKind::OutcomeUnknown) => "gui.agent.status.unknown",
        ToolStatus::Failed(FailureKind::NotRun) => "gui.agent.status.not_run",
        ToolStatus::Failed(FailureKind::Cancelled) | ToolStatus::Stopped => "gui.agent.status.stopped",
        ToolStatus::Failed(_) => "gui.agent.status.failed",
    };
    i18n::text(key)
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
    }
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
        about = about.push(container(selector(app)).padding([XS, SM]));
        let sent_to =
            i18n::text_with("gui.agent.sent_to", &[("provider", &provider_label(&app.gui_settings().agent_provider))]);
        let mut disclosure = row![container(wrapped_label(sent_to, palette.fg_dim)).width(Length::Fill)].spacing(SM);
        if app.agent_provider() == ProviderKind::ChatGpt {
            let manage = compact_button(&tr("Manage usage"), Some(Message::ChatGptUsagePressed), palette);
            disclosure = disclosure.push(manage);
        }
        about = about.push(container(disclosure).padding([XS, SM])).push(hairline_across(palette));
        if let Some(reason) = readiness.reason() {
            about = about.push(container(wrapped_label(reason, palette.fg_muted)).padding(SM));
        }
    }
    let mut tokens = column![];
    if let Some((input, output)) = conversation.and_then(|conversation| conversation.usage) {
        let counts =
            i18n::text_with("gui.agent.tokens", &[("input", &input.to_string()), ("output", &output.to_string())]);
        tokens = tokens.push(container(label(counts, palette.fg_dim)).padding([XS, SM]));
    }
    let mut asking = column![];
    if let Some(shown) = card {
        asking = asking.push(hairline_across(palette)).push(card::view(shown, app.window_size().height, palette));
    }
    let mut content = column![header(app, conversation), about, stream(palette, conversation), tokens, asking];
    if readiness.can_send() {
        let running = conversation.is_some_and(|conversation| conversation.running);
        content = content.push(hairline_across(palette)).push(composer(app, running));
    }
    let framed = container(content).padding(HAIRLINE).width(Length::Fixed(width)).height(Length::Fill);
    Some(framed.style(crate::view::panel_frame(palette)).into())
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
        AgentMode::Ask => "gui.agent.mode.ask",
        AgentMode::Auto => "gui.agent.mode.auto",
        AgentMode::Allow => "gui.agent.mode.allow",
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
    if !app.agent_mode_selectable() {
        return label(mode_label(chosen), palette.fg_muted).into();
    }
    let choices = [AgentMode::Ask, AgentMode::Auto, AgentMode::Allow].map(ModeChoice);
    pick_list(choices, Some(ModeChoice(chosen)), |picked: ModeChoice| Message::AgentModePicked(picked.0))
        .text_size(13.0)
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette))
        .into()
}

fn header<'a>(app: &'a App, conversation: Option<&'a Conversation>) -> Element<'a, Message> {
    let palette = app.palette();
    let can_reset = conversation.is_some_and(|conversation| !conversation.running);
    let new_chat = compact_button(&tr("New chat"), can_reset.then_some(Message::AgentNewChatPressed), palette);
    let close = compact_button("×", Some(Message::AgentToggled), palette);
    let title = bold_label(tr("Agent"), palette.fg_bright);
    let close = hinted(close, tr("Close"), tooltip::Position::Bottom, palette);
    let line = row![title, container(mode_selector(app)).width(Length::Fill), new_chat, close]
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

fn stream<'a>(palette: &Palette, conversation: Option<&'a Conversation>) -> Element<'a, Message> {
    let entries = conversation.map_or(&[][..], |conversation| &conversation.entries);
    let mut shown = column![].spacing(SM).padding(SM).width(Length::Fill);
    for (index, entry) in entries.iter().enumerate() {
        shown = shown.push(match entry {
            Entry::User(text) => container(block(text, palette.fg_bright, Font::DEFAULT))
                .padding(SM)
                .width(Length::Fill)
                .style(filled(palette.surface))
                .into(),
            Entry::Answer(text) => {
                column![block(text, palette.fg, Font::DEFAULT), copy_button(index, palette)].spacing(XS).into()
            }
            Entry::Tool(row) => tool(palette, index, row),
            Entry::Notice(notice) => notice_line(palette, notice),
            Entry::Divider => {
                column![hairline_across(palette), label(tr("New conversation"), palette.fg_dim)].spacing(XS).into()
            }
        });
    }
    scrollable(shown)
        .id(App::agent_stream_id())
        .on_scroll(|viewport| Message::AgentScrolled { at_end: viewport.absolute_offset_reversed().y <= END_SLACK })
        .height(Length::Fill)
        .style(crate::view::scroll::style(palette))
        .into()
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
        })
    });
    let exit = entry.exit.map(|exit| i18n::text_with("gui.agent.row.exit", &[("status", &exit.to_string())]));
    let parts: Vec<String> = approval.into_iter().chain(exit).collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

fn tool<'a>(palette: &Palette, index: usize, entry: &ToolRow) -> Element<'a, Message> {
    let marker = if entry.expanded { "▾" } else { "▸" };
    let command = command_text(entry);
    let summary = match command {
        Some(_) => i18n::text("gui.agent.row.command"),
        None => fit(&format!("{} {}", entry.name, entry.arguments), TOOL_SUMMARY_CELLS),
    };
    let line = row![
        label(marker, palette.fg_muted),
        label(summary, palette.fg),
        space().width(Length::Fill),
        label(status_text(entry.status), palette.fg_muted),
    ]
    .spacing(XS);
    let head = button(line)
        .padding([XS, 0.0])
        .width(Length::Fill)
        .style(flat(palette, palette.fg, true))
        .on_press(Message::AgentRowToggled(entry.id.clone()));
    let mut shown = column![head].spacing(XS);
    if let Some(command) = &command {
        shown = shown.push(block(command, palette.fg, Font::MONOSPACE));
        if let Some(detail) = command_detail(entry) {
            shown = shown.push(label(detail, palette.fg_muted));
        }
    }
    if entry.expanded {
        if command.is_none() {
            let arguments = format!("{} {}", entry.name, entry.arguments);
            shown = shown.push(block(&arguments, palette.fg_muted, Font::MONOSPACE));
        }
        if let Some(output) = &entry.output {
            let output = container(block(output.as_str(), palette.fg, Font::MONOSPACE))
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
    let mut shown = column![block(&notice.text, color, Font::DEFAULT)].spacing(XS);
    if notice.open_settings {
        shown = shown.push(text_button(&tr("Open Settings"), Some(Message::AgentOpenSettings), Look::Primary, palette));
    }
    shown.into()
}

fn composer(app: &App, running: bool) -> Element<'_, Message> {
    let palette = app.palette();
    let style = *palette;
    let draft = app.agent_draft();
    let editor = text_editor(draft)
        .placeholder(tr("Ask about this server"))
        .on_action(Message::AgentComposer)
        .key_binding(composer_binding)
        .size(TEXT_SIZE)
        .font(Font::DEFAULT)
        .min_height(COMPOSER_MIN_HEIGHT)
        .max_height(COMPOSER_MAX_HEIGHT)
        .style(move |_, status| super::input::editor_face(&style, status));
    let action = if running {
        text_button(&tr("Stop"), Some(Message::AgentStopPressed), Look::Normal, palette)
    } else {
        let press = (!draft.text().trim().is_empty()).then_some(Message::AgentSendPressed);
        text_button(&tr("Send"), press, Look::Primary, palette)
    };
    container(column![editor, row![space().width(Length::Fill), action]].spacing(SM)).padding(SM).into()
}

#[cfg(test)]
mod tests;

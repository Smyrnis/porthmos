use std::collections::HashMap;
use std::time::Instant;

use iced::widget::Id;
use iced::widget::operation::{self, RelativeOffset};
use iced::widget::text_editor::{Action as Edit, Content, Motion};
use iced::{Size, Task};
use porthmos_core::{AgentId, CardId, Command, ProviderKind, Severity, i18n};

use super::{App, Message};
use crate::agent::{Conversations, Entry};
use crate::geometry::{AGENT_MIN_WINDOW, HAIRLINE, agent_width};
use crate::settings_view::{ChatGptSignIn, PROVIDERS};
use crate::shortcuts::{self, Action};
use crate::view::agent::{Readiness, readiness};

#[derive(Default)]
pub struct AgentPanel {
    open: bool,
    pub(in crate::app) conversations: Conversations,
    drafts: HashMap<String, Content>,
    pub(in crate::app) key_session_only: [bool; PROVIDERS.len()],
    pub(in crate::app) chatgpt: ChatGptSignIn,
    pub(in crate::app) escaped: bool,
    shown: Option<String>,
    shown_card: Option<CardId>,
    blank: Content,
}

impl App {
    pub fn agent_stream_id() -> Id {
        Id::new("agent-stream")
    }

    pub fn agent_card_body_id() -> Id {
        Id::new("agent-card-body")
    }

    pub fn agent_open(&self) -> bool {
        self.agent.open
    }

    pub fn agent_provider(&self) -> ProviderKind {
        self.gui_settings.agent_provider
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
        readiness(session, entry)
    }

    pub fn agent_copy_text(&self, index: usize) -> Option<String> {
        match self.agent.conversations.get(self.agent_name()?)?.entries.get(index)? {
            Entry::Answer(answer) => Some(answer.clone()),
            Entry::Tool(row) => row.output.as_ref().map(|output| output.as_str().to_string()),
            _ => None,
        }
    }

    pub fn content_size(&self) -> Size {
        let panel = agent_width(self.window_size.width, self.agent.open);
        if panel == 0.0 {
            return self.window_size;
        }
        Size::new(self.window_size.width - panel - HAIRLINE, self.window_size.height)
    }

    pub(in crate::app) fn toggle_agent(&mut self) {
        let narrow = agent_width(self.window_size.width, true) == 0.0;
        if narrow {
            let width = AGENT_MIN_WINDOW.to_string();
            self.push_notice(Severity::Info, i18n::text_with("gui.agent.too_narrow", &[("width", &width)]));
        }
        self.agent.open = !self.agent.open && !narrow;
    }

    pub(in crate::app) fn agent_snap(&mut self) -> Task<Message> {
        let drawn = agent_width(self.window_size.width, self.agent.open) > 0.0;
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
                    Some(Action::ToggleAgent | Action::Palette | Action::Settings | Action::Quit)
                ) {
                    return self.press_key(press);
                }
            }
            Message::AgentComposerEscaped => self.agent.escaped = true,
            Message::AgentScrolled { at_end: true } => return Self::agent_stream_end(),
            Message::AgentSendPressed => self.send_to_agent(),
            Message::AgentStopPressed => {
                let running = self
                    .agent_name()
                    .and_then(|name| self.agent.conversations.get(name))
                    .and_then(|conversation| conversation.running_agent());
                if let Some(agent) = running {
                    self.core.send(Command::AgentCancel { agent });
                }
            }
            Message::AgentNewChatPressed => {
                let Some(name) = self.agent_name().map(str::to_string) else {
                    return Task::none();
                };
                if let Some(agent) = self.agent.conversations.reset(&name) {
                    self.core.send(Command::AgentReset { agent });
                }
            }
            Message::AgentCardAnswered(allow) => self.answer_agent_card(allow),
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

    fn answer_agent_card(&mut self, allow: bool) {
        let Some(name) = self.agent_name().map(str::to_string) else {
            return;
        };
        if let Some((agent, card)) = self.agent.conversations.answer(&name, allow, Instant::now()) {
            self.core.send(Command::AgentDecide { agent, card, allow });
        }
    }

    fn send_to_agent(&mut self) {
        if !self.agent_readiness().can_send() {
            return;
        }
        let Some((session, name)) = self.sessions.active().map(|session| (session.id, session.name.clone())) else {
            return;
        };
        let Some(text) = self.agent.drafts.get(&name).map(|draft| draft.text().trim().to_string()) else {
            return;
        };
        let Some(agent) = self.agent.conversations.send(&name, session, &text) else {
            return;
        };
        self.agent.drafts.remove(&name);
        self.agent.shown = None;
        self.core.send(Command::AgentSend { agent, session, text });
    }
}

#[cfg(test)]
mod tests;

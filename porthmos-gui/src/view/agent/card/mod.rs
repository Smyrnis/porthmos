use iced::widget::text::Wrapping;
use iced::widget::{column, container, row, scrollable, space, text_input};
use iced::{Element, Length, Padding};
use porthmos_core::i18n::label as tr;
use porthmos_core::{ApprovalAsk, ApprovalCard, CardAnswer, Caution, RunsAs, i18n, size_text};
use porthmos_ui::{SANS, SANS_SEMIBOLD, code_mono};
use unicode_width::UnicodeWidthChar;

use super::provider_label;
use crate::agent::Card;
use crate::app::{App, Message};
use crate::theme::Palette;
use crate::view::button::{Look, compact_button, text_button};
use crate::view::spacing::{SM, XS};
use crate::view::text_fit::{fit, multiline};
use crate::view::{filled, label, wrapped_label};

const PREVIEW_LINES: usize = 6;
const PREVIEW_CHARS: usize = 600;
const PREVIEW_ROWS: usize = 8;
const PREVIEW_ROW_CELLS: usize = 32;
const TAB_CELLS: usize = 4;
const NAME_CELLS: usize = 80;
const MARK: char = '·';
const CARD_RESERVED: f32 = 330.0;
const BODY_MIN_HEIGHT: f32 = 80.0;

pub fn body_height(window_height: f32) -> f32 {
    (window_height - CARD_RESERVED).max(BODY_MIN_HEIGHT)
}

fn draws_as_nothing(character: char) -> bool {
    (character.is_whitespace() && !matches!(character, ' ' | '\n' | '\t' | '\r'))
        || matches!(
            character,
            '\u{ad}'
                | '\u{34f}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{890}'..='\u{891}'
                | '\u{8e2}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{110bd}'
                | '\u{110cd}'
                | '\u{13430}'..='\u{1343f}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

pub(super) fn marked(text: &str) -> String {
    let text: String =
        text.chars().map(|character| if draws_as_nothing(character) { MARK } else { character }).collect();
    multiline(&text)
}

fn cells(character: char) -> usize {
    match character {
        '\t' => TAB_CELLS,
        '\n' => 0,
        other if draws_as_nothing(other) => 1,
        other => other.width().unwrap_or(1),
    }
}

pub fn preview(text: &str) -> (String, bool) {
    let (mut end, mut rows, mut chars) = (0, 0, 0);
    for line in text.split_inclusive('\n').take(PREVIEW_LINES) {
        rows += 1;
        let mut filled = 0;
        for character in line.chars() {
            filled += cells(character);
            if filled > PREVIEW_ROW_CELLS {
                rows += 1;
                filled = cells(character);
            }
            if rows > PREVIEW_ROWS || chars == PREVIEW_CHARS {
                return (text[..end].to_string(), false);
            }
            chars += 1;
            end += character.len_utf8();
        }
        if rows > PREVIEW_ROWS {
            break;
        }
    }
    (text[..end].to_string(), end == text.len())
}

fn why(caution: Caution) -> String {
    i18n::text(match caution {
        Caution::Removes => "gui.agent.card.why.removes",
        Caution::Disk => "gui.agent.card.why.disk",
        Caution::Power => "gui.agent.card.why.power",
        Caution::Lockout => "gui.agent.card.why.lockout",
        Caution::Wide => "gui.agent.card.why.wide",
        Caution::Unreadable => "gui.agent.card.why.unreadable",
        Caution::Overwrites => "gui.agent.card.why.overwrites",
        Caution::Sends => "gui.agent.card.why.sends",
        Caution::Opens => "gui.agent.card.why.opens",
    })
}

/// The "why this needs care" line of a command card, drawn in the warning colour.
pub fn caution_line(ask: &ApprovalAsk) -> Option<String> {
    match ask {
        ApprovalAsk::Run { caution, .. } => caution.map(why),
        ApprovalAsk::Send { .. } => None,
    }
}

fn privilege_line(privilege: &RunsAs) -> Option<String> {
    match privilege {
        RunsAs::Elevated => Some(i18n::text("gui.agent.card.runs.elevated")),
        RunsAs::Root => Some(i18n::text("gui.agent.card.runs.root")),
        RunsAs::User(user) => Some(i18n::text_with("gui.agent.card.runs.user", &[("user", &fit(user, NAME_CELLS))])),
        RunsAs::Unknown => None,
    }
}

pub fn claims(ask: &ApprovalAsk) -> Vec<(String, String)> {
    let ApprovalAsk::Run { verify, undo, .. } = ask else {
        return Vec::new();
    };
    [("gui.agent.card.claims_check", verify), ("gui.agent.card.claims_undo", undo)]
        .into_iter()
        .filter_map(|(key, text)| Some((i18n::text(key), shown_command(text.as_ref()?.as_str()))))
        .collect()
}

pub fn summary(approval: &ApprovalCard, waiting: usize) -> Vec<String> {
    let connection = fit(&approval.connection, NAME_CELLS);
    let tool = fit(&approval.tool.replace('_', " "), NAME_CELLS);
    let heading = if approval.production {
        i18n::text_with("gui.agent.card.heading", &[("connection", &connection)])
    } else {
        connection
    };
    let mut shown = vec![heading, i18n::text_with("gui.agent.card.position", &[("count", &waiting.to_string())])];
    match &approval.ask {
        ApprovalAsk::Run { caution, privilege, .. } => {
            shown.push(if approval.tool == "run_command" {
                i18n::text("gui.agent.card.command")
            } else {
                i18n::text_with("gui.agent.card.run", &[("tool", &tool)])
            });
            shown.extend(caution.map(why));
            shown.extend(privilege_line(privilege));
        }
        ApprovalAsk::Send { text, truncated, provider } => {
            let to = [("tool", tool.as_str()), ("provider", &provider_label(provider))];
            shown.push(i18n::text_with("gui.agent.card.send", &to));
            let lines = i18n::plural("gui.agent.card.lines", text.as_str().lines().count());
            let size = size_text(text.as_str().len() as u64);
            shown.push(i18n::text_with("gui.agent.card.measure", &[("lines", &lines), ("size", &size)]));
            if *truncated {
                shown.push(i18n::text("gui.agent.card.cut"));
            }
        }
    }
    shown
}

pub(super) fn shown_command(command: &str) -> String {
    marked(&command.replace('\r', &MARK.to_string()))
}

pub fn body(approval: &ApprovalCard, opened: bool) -> String {
    match &approval.ask {
        ApprovalAsk::Run { command, .. } => shown_command(command.as_str()),
        ApprovalAsk::Send { text, .. } if opened => marked(text.as_str()),
        ApprovalAsk::Send { text, .. } => marked(&preview(text.as_str()).0),
    }
}

pub fn verbs(ask: &ApprovalAsk) -> (String, String) {
    match ask {
        ApprovalAsk::Run { .. } => (tr("Decline"), tr("Run")),
        ApprovalAsk::Send { .. } => (tr("Withhold"), tr("Send")),
    }
}

pub fn remember_verb(ask: &ApprovalAsk, tool: &str) -> Option<String> {
    let ApprovalAsk::Run { command, rememberable: true, .. } = ask else {
        return None;
    };
    Some(if !porthmos_core::changes_server(tool) {
        tr("Allow reads in this chat")
    } else if porthmos_core::CommandRules::allowing(command.as_str()).is_some() {
        tr("Always allow this command")
    } else {
        tr("Allow this command in this chat")
    })
}

pub fn view<'a>(
    shown: &Card, reason: &str, sudo_password: &str, window_height: f32, palette: &Palette,
) -> Element<'a, Message> {
    let mut lines = summary(&shown.approval, shown.waiting).into_iter();
    let heading = lines.next().unwrap_or_default();
    let position = lines.next().unwrap_or_default();
    let question = lines.next().unwrap_or_default();
    let heading_color = if shown.approval.production { palette.err } else { palette.fg_bright };
    let heading = wrapped_label(heading, heading_color).font(SANS_SEMIBOLD).wrapping(Wrapping::WordOrGlyph);
    let top = row![container(heading).width(Length::Fill), label(position, palette.fg_muted)].spacing(SM);
    let mut content = column![top, wrapped_label(question, palette.fg_bright)].spacing(XS);
    let caution = caution_line(&shown.approval.ask);
    for line in lines {
        let color = if caution.as_ref() == Some(&line) { palette.warn } else { palette.fg_muted };
        content = content.push(wrapped_label(line, color));
    }
    let text = wrapped_label(body(&shown.approval, shown.opened), palette.fg)
        .font(code_mono())
        .wrapping(Wrapping::WordOrGlyph);
    content = content.push(container(text).padding(SM).width(Length::Fill).style(filled(palette.bg)));
    for (title, claim) in claims(&shown.approval.ask) {
        content = content.push(wrapped_label(title, palette.fg_muted));
        content = content.push(wrapped_label(claim, palette.fg_muted).wrapping(Wrapping::WordOrGlyph));
    }
    if let ApprovalAsk::Send { text, .. } = &shown.approval.ask
        && !shown.opened
        && !preview(text.as_str()).1
    {
        content = content.push(compact_button(&tr("Show all"), Some(Message::AgentCardOpened), palette));
    }
    let (refuse, allow) = verbs(&shown.approval.ask);
    let allowed = shown.can_allow().then_some(Message::AgentCardAnswered(CardAnswer::Allow));
    let decline = Some(Message::AgentCardAnswered(CardAnswer::Decline));
    let answers = row![
        space().width(Length::Fill),
        text_button(&refuse, decline, Look::Primary, palette),
        text_button(&allow, allowed, Look::Normal, palette),
    ]
    .spacing(SM);
    let mut buttons = column![answers].spacing(XS);
    if let Some(verb) = remember_verb(&shown.approval.ask, &shown.approval.tool) {
        let remember = Some(Message::AgentCardAnswered(CardAnswer::Remember));
        let always = text_button(&verb, remember, Look::Normal, palette);
        buttons = buttons.push(row![space().width(Length::Fill), always]);
    }
    if matches!(shown.approval.ask, ApprovalAsk::Run { privilege: RunsAs::Elevated, .. }) {
        let password = text_input(&tr("sudo password (used once, never shown to the agent)"), sudo_password)
            .secure(true)
            .style(crate::view::input::style(palette))
            .on_input(Message::AgentSudoPasswordTyped)
            .size(porthmos_ui::text::BODY)
            .font(SANS);
        buttons = buttons.push(password);
    }
    if matches!(shown.approval.ask, ApprovalAsk::Run { .. }) {
        let why = text_input(&tr("Reason for declining (optional)"), reason)
            .style(crate::view::input::style(palette))
            .on_input(Message::AgentDeclineReasonTyped)
            .size(porthmos_ui::text::BODY)
            .font(SANS);
        buttons = buttons.push(why);
    }
    let scrolled =
        scrollable(content).spacing(XS).id(App::agent_card_body_id()).style(crate::view::scroll::style(palette));
    let mut stacked = column![];
    if shown.alternate {
        stacked = stacked.push(space());
    }
    let stacked = stacked
        .push(container(scrolled).max_height(body_height(window_height)))
        .push(container(buttons).padding(Padding::ZERO.top(XS)));
    container(stacked).padding(SM).width(Length::Fill).into()
}

#[cfg(test)]
mod tests;

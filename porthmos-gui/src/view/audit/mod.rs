use chrono::Local;
use iced::widget::{column, container, pick_list, row, scrollable, tooltip};
use iced::{Alignment, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{AuditActor, AuditOutcome, AuditRecord, AuditStatus};
use porthmos_ui::table::{column_header, table_row};

use super::button::{Look, hinted_if, text_button};
use super::text_fit::fit;
use super::{bold_label, hairline_across, label, wrapped_label};
use crate::app::{App, AuditSide, Message};
use crate::theme::Palette;
use crate::view::spacing::{MD, SM, XS};

const ACTION_CELLS: usize = 40;
const TIME_WIDTH: f32 = 130.0;
const ACTOR_WIDTH: f32 = 70.0;
const CONNECTION_WIDTH: f32 = 180.0;
const CONNECTION_CELLS: usize = 24;
const ACTOR_FILTER_WIDTH: f32 = 120.0;
const SUMMARY_CELLS: usize = 100;
const OUTCOME_WIDTH: f32 = 96.0;
const DETAIL_INDENT: f32 = TIME_WIDTH + ACTOR_WIDTH + CONNECTION_WIDTH + 3.0 * SM;
const FILTER_WIDTH: f32 = 220.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter(pub Option<String>);

impl std::fmt::Display for Filter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(name) => formatter.write_str(&fit(name, 28)),
            None => formatter.write_str(&i18n::text("gui.audit.all_connections")),
        }
    }
}

pub fn status_text(status: &AuditStatus) -> String {
    match status {
        AuditStatus::Intact { records } => i18n::plural("gui.audit.intact", *records as usize),
        AuditStatus::Recovered { faults, .. } => {
            let lines = faults.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
            i18n::text_with("gui.audit.recovered", &[("lines", &lines)])
        }
        AuditStatus::Broken { at_line, .. } => i18n::text_with("gui.audit.broken", &[("line", &at_line.to_string())]),
        AuditStatus::Unavailable => i18n::text("gui.audit.unavailable"),
    }
}

pub fn status_color(status: &AuditStatus, palette: &Palette) -> Color {
    match status {
        AuditStatus::Intact { .. } => palette.fg_muted,
        _ => palette.err,
    }
}

pub fn outcome_text(outcome: AuditOutcome) -> String {
    i18n::text(match outcome {
        AuditOutcome::Ok => "gui.audit.outcome.ok",
        AuditOutcome::Failed => "gui.audit.outcome.failed",
        AuditOutcome::Denied => "gui.audit.outcome.denied",
        AuditOutcome::Cancelled => "gui.audit.outcome.cancelled",
        AuditOutcome::Approved => "gui.audit.outcome.approved",
        AuditOutcome::Declined => "gui.audit.outcome.declined",
        AuditOutcome::Requested => "gui.audit.outcome.requested",
    })
}

pub fn outcome_color(outcome: AuditOutcome, palette: &Palette) -> Color {
    match outcome {
        AuditOutcome::Ok => palette.ok,
        AuditOutcome::Failed | AuditOutcome::Denied => palette.err,
        _ => palette.fg_muted,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ResultFilter(Option<AuditOutcome>);

impl std::fmt::Display for ResultFilter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0.map_or_else(|| tr("Any result"), outcome_text))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Actor(Option<AuditSide>);

impl std::fmt::Display for Actor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&match self.0 {
            Some(AuditSide::You) => tr("You"),
            Some(AuditSide::Agent) => tr("Agent"),
            None => tr("Everyone"),
        })
    }
}

pub fn columns(record: &AuditRecord) -> [String; 4] {
    let when = record.time.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string();
    let who = match &record.actor {
        AuditActor::User => tr("You"),
        AuditActor::System => "Porthmos".to_string(),
        AuditActor::Agent(_) => tr("Agent"),
    };
    let place = [record.connection.as_str(), record.environment.as_str()];
    let mut parts = place.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
    parts.dedup();
    let place = parts.join(" \u{b7} ");
    [when, who, place, record.action.clone()]
}

fn cell<'a>(text: String, width: Length, color: Color) -> Element<'a, Message> {
    let shown = label(text, color).wrapping(iced::widget::text::Wrapping::None);
    container(shown).width(width).clip(true).into()
}

fn head<'a>(palette: &Palette) -> Element<'a, Message> {
    let dim = palette.fg_dim;
    let titles = row![
        cell(tr("Time"), Length::Fixed(TIME_WIDTH), dim),
        cell(tr("Who"), Length::Fixed(ACTOR_WIDTH), dim),
        cell(tr("Connection"), Length::Fixed(CONNECTION_WIDTH), dim),
        cell(tr("Action"), Length::Fill, dim),
        cell(tr("Result"), Length::Fixed(OUTCOME_WIDTH), dim),
    ]
    .spacing(SM);
    column_header(titles, palette)
}

fn entry<'a>(record: &AuditRecord, palette: &Palette) -> Element<'a, Message> {
    let [when, who, place, action] = columns(record);
    let line = row![
        cell(when, Length::Fixed(TIME_WIDTH), palette.fg_muted),
        cell(who, Length::Fixed(ACTOR_WIDTH), palette.fg),
        cell(fit(&place, CONNECTION_CELLS), Length::Fixed(CONNECTION_WIDTH), palette.fg),
        cell(fit(&action, ACTION_CELLS), Length::Fill, palette.fg_bright),
        cell(outcome_text(record.outcome), Length::Fixed(OUTCOME_WIDTH), outcome_color(record.outcome, palette)),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    let short = fit(&record.summary, SUMMARY_CELLS);
    let hint = (short != record.summary).then(|| record.summary.clone());
    let summary = hinted_if(label(short, palette.fg_dim).into(), hint, tooltip::Position::Bottom, palette);
    let indent = iced::Padding { left: DETAIL_INDENT + SM, bottom: XS, ..iced::Padding::ZERO };
    column![table_row(line, false, palette), container(summary).padding(indent).width(Length::Fill).clip(true)].into()
}

pub fn controls(app: &App) -> Vec<Element<'_, Message>> {
    let palette = app.palette();
    let state = app.audit();
    let mut choices = vec![Filter(None)];
    choices.extend(state.connections().into_iter().map(|name| Filter(Some(name))));
    let filter = pick_list(choices, Some(Filter(state.connection.clone())), |chosen: Filter| {
        Message::AuditConnectionChosen(chosen.0)
    })
    .text_size(13.0)
    .width(Length::Fixed(FILTER_WIDTH))
    .style(crate::view::dropdown::style(palette))
    .menu_style(crate::view::dropdown::menu_style(palette));
    let actors = [None, Some(AuditSide::You), Some(AuditSide::Agent)].map(Actor);
    let actor = pick_list(actors, Some(Actor(state.actor)), |chosen: Actor| Message::AuditActorChosen(chosen.0))
        .text_size(13.0)
        .width(Length::Fixed(ACTOR_FILTER_WIDTH))
        .style(crate::view::dropdown::style(palette))
        .menu_style(crate::view::dropdown::menu_style(palette));
    let outcomes = [
        None,
        Some(AuditOutcome::Ok),
        Some(AuditOutcome::Failed),
        Some(AuditOutcome::Denied),
        Some(AuditOutcome::Declined),
        Some(AuditOutcome::Cancelled),
    ]
    .map(ResultFilter);
    let outcome = pick_list(outcomes, Some(ResultFilter(state.outcome)), |chosen: ResultFilter| {
        Message::AuditOutcomeChosen(chosen.0)
    })
    .text_size(13.0)
    .width(Length::Fixed(ACTOR_FILTER_WIDTH))
    .style(crate::view::dropdown::style(palette))
    .menu_style(crate::view::dropdown::menu_style(palette));
    let copy = (state.shown().next().is_some()).then_some(Message::AuditCopyPressed);
    let refresh = (!state.loading).then_some(Message::AuditRefreshPressed);
    vec![
        filter.into(),
        actor.into(),
        outcome.into(),
        text_button(
            &if state.every_step { tr("Group steps") } else { tr("Show every step") },
            Some(Message::AuditFoldToggled),
            Look::Normal,
            palette,
        ),
        text_button(&tr("Copy"), copy, Look::Normal, palette),
        text_button(&tr("Refresh"), refresh, Look::Normal, palette),
    ]
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let state = app.audit();
    let mut list = column![].padding([0.0, MD]).width(Length::Fill);
    if state.records.is_empty() {
        let nothing = if state.loading { tr("Loading\u{2026}") } else { i18n::text("gui.audit.empty") };
        list = list.push(container(bold_label(nothing, palette.fg_dim)).padding(MD));
    }
    for record in state.shown() {
        list = list.push(entry(record, palette));
    }
    let list = scrollable(list).height(Length::Fill).style(crate::view::scroll::style(palette));
    let titles = (!state.records.is_empty()).then(|| head(palette));
    let list = column![].push(titles).push(list);
    match &state.status {
        Some(status) => {
            let note = wrapped_label(status_text(status), status_color(status, palette));
            column![container(note).padding(MD), hairline_across(palette), list].into()
        }
        None => list.into(),
    }
}

#[cfg(test)]
mod tests;

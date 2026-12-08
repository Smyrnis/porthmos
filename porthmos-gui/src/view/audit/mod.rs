use chrono::Local;
use iced::widget::{column, container, pick_list, row, scrollable, space, tooltip};
use iced::{Alignment, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{AuditActor, AuditOutcome, AuditRecord, AuditStatus};

use super::button::{Look, hinted, text_button};
use super::text_fit::fit;
use super::{bold_label, hairline_across, label, wrapped_label};
use crate::app::{App, Message};
use crate::theme::Palette;
use crate::view::spacing::{MD, SM, XS};

const HEAD_CELLS: usize = 90;
const SUMMARY_CELLS: usize = 100;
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

pub fn head_text(record: &AuditRecord) -> String {
    let when = record.time.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string();
    let who = match &record.actor {
        AuditActor::User => tr("You"),
        AuditActor::System => "Porthmos".to_string(),
        AuditActor::Agent(_) => tr("Agent"),
    };
    let parts = [when, who, record.connection.clone(), record.environment.clone(), record.action.clone()];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" \u{b7} ")
}

fn entry<'a>(record: &AuditRecord, palette: &Palette) -> Element<'a, Message> {
    let head = row![
        label(fit(&head_text(record), HEAD_CELLS), palette.fg),
        space().width(Length::Fill),
        label(outcome_text(record.outcome), outcome_color(record.outcome, palette)),
    ]
    .spacing(SM);
    let short = fit(&record.summary, SUMMARY_CELLS);
    let cut = short != record.summary;
    let summary = label(short, palette.fg_dim);
    let summary: Element<'a, Message> = if cut {
        hinted(summary.into(), record.summary.clone(), tooltip::Position::Bottom, palette)
    } else {
        summary.into()
    };
    column![head, container(summary).width(Length::Fill).clip(true)].spacing(XS).into()
}

pub fn view(app: &App) -> Element<'_, Message> {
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
    let refresh = (!state.loading).then_some(Message::AuditRefreshPressed);
    let bar = row![filter, space().width(Length::Fill), text_button(&tr("Refresh"), refresh, Look::Normal, palette)]
        .spacing(SM)
        .align_y(Alignment::Center);
    let mut top = column![bar].spacing(SM);
    if let Some(status) = &state.status {
        top = top.push(wrapped_label(status_text(status), status_color(status, palette)));
    }
    let mut list = column![].spacing(MD).padding(MD).width(Length::Fill);
    if state.records.is_empty() {
        let nothing = if state.loading { tr("Loading\u{2026}") } else { i18n::text("gui.audit.empty") };
        list = list.push(bold_label(nothing, palette.fg_dim));
    }
    for record in state.shown() {
        list = list.push(entry(record, palette));
    }
    column![
        container(top).padding(MD),
        hairline_across(palette),
        scrollable(list).height(Length::Fill).style(crate::view::scroll::style(palette)),
    ]
    .into()
}

#[cfg(test)]
mod tests;

use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::{EnvironmentTier, HealthSnapshot, PortsSnapshot, ServicesSnapshot};
use porthmos_ui::{SANS, SANS_SEMIBOLD, text as scale};

use super::environment::{badge_color, chip_face, chip_text as tier_text};
use super::label;
use super::spacing::{LG, MD, SM, XS};
use crate::app::{App, Message};
use crate::geometry::SERVER_HEADER_HEIGHT;
use crate::health_view::uptime_text;
use crate::ports_view::reaches_network;
use crate::theme::Palette;

const SEPARATOR: &str = " \u{b7} ";
const CHIP_DOT: &str = "\u{25cf}";

pub fn chip_text(name: &str, tier: Option<EnvironmentTier>) -> String {
    match tier {
        Some(tier) => format!("{CHIP_DOT} {name}{SEPARATOR}{}", tier_text(tier)),
        None => format!("{CHIP_DOT} {name}"),
    }
}

fn joined(parts: Vec<String>) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(SEPARATOR))
}

pub fn overview_summary(snapshot: &HealthSnapshot) -> Option<String> {
    let host = &snapshot.host;
    let cores = snapshot.cpu.cores.map(|cores| i18n::plural("gui.server.summary_cores", cores as usize));
    let up =
        host.uptime_seconds.map(|seconds| i18n::text_with("gui.server.summary_up", &[("time", &uptime_text(seconds))]));
    joined([host.hostname.clone(), host.os.clone(), host.kernel.clone(), cores, up].into_iter().flatten().collect())
}

pub fn services_summary(snapshot: &ServicesSnapshot) -> Option<String> {
    let running = snapshot.units.iter().filter(|unit| unit.sub == "running").count();
    let failed = snapshot.units.iter().filter(|unit| unit.active == porthmos_core::ActiveState::Failed).count();
    let count = |key: &str, number: usize| i18n::text_with(key, &[("count", &number.to_string())]);
    joined(vec![
        i18n::text_with("gui.server.summary_init", &[("init", snapshot.init.word())]),
        i18n::plural("gui.server.summary_services", snapshot.units.len()),
        count("gui.server.summary_running", running),
        count("gui.server.summary_failed", failed),
    ])
}

pub fn ports_summary(snapshot: &PortsSnapshot) -> Option<String> {
    let open = snapshot.listening.iter().filter(|socket| reaches_network(&socket.local)).count();
    let count = |key: &str, number: usize| i18n::text_with(key, &[("count", &number.to_string())]);
    joined(vec![
        count("gui.server.summary_listening", snapshot.listening.len()),
        count("gui.server.summary_open", open),
        count("gui.server.summary_local", snapshot.listening.len() - open),
    ])
}

fn chip<'a>(app: &App, palette: &Palette) -> Option<Element<'a, Message>> {
    let session = app.sessions().by_id(app.health_target()?)?;
    let tier = app.manager().entries().iter().find(|entry| entry.name == session.name).and_then(|entry| entry.tier());
    let color = tier.map_or(palette.fg_muted, |tier| badge_color(tier, palette));
    let shown = chip_text(&session.name, tier);
    Some(container(label(shown, color)).padding([0.0, SM]).style(move |_| chip_face(color)).into())
}

pub fn header<'a>(
    app: &App, title: String, summary: Option<String>, actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let palette = app.palette();
    let mut heading = row![text(title).size(scale::TITLE).font(SANS_SEMIBOLD).color(palette.fg_bright)]
        .spacing(MD)
        .align_y(Alignment::Center);
    if let Some(chip) = chip(app, palette) {
        heading = heading.push(chip);
    }
    let mut lines = column![heading].spacing(XS);
    if let Some(summary) = summary {
        lines =
            lines.push(text(summary).size(scale::BODY).font(SANS).color(palette.fg_dim).wrapping(text::Wrapping::None));
    }
    let actions = row(actions).spacing(SM).align_y(Alignment::Center);
    container(row![lines, space().width(Length::Fill), actions].align_y(Alignment::Center))
        .padding([0.0, LG])
        .width(Length::Fill)
        .height(Length::Fixed(SERVER_HEADER_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

#[cfg(test)]
mod tests;

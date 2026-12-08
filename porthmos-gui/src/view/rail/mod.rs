use std::sync::OnceLock;

use iced::widget::{button as button_widget, column, container, row, space, svg, tooltip};
use iced::{Alignment, Element, Length};
use porthmos_core::i18n;

use super::button::{flat, hinted, icon_button, nav_face, with_keys};
use super::spacing::{SM, TIGHT, XS};
use super::{filled, label};
use crate::app::{App, Message};
use crate::geometry::{RAIL_WIDTH, rail_width};
use crate::icons::Icon;
use crate::shortcuts::Action;
use crate::workspace::{HealthSection, Workspace};

const ICON_SIZE: f32 = 18.0;
const BUTTON_SIZE: f32 = 34.0;
const LOGO_SIZE: f32 = 26.0;
const LOGO: &[u8] = include_bytes!("../../../../assets/icon/porthmos.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    Files,
    Connections,
    Terminal,
    Health,
    Logs,
    Tunnels,
    Keys,
    Snippets,
    Audit,
    Settings,
}

impl Rail {
    pub const ALL: [Rail; 10] = [
        Rail::Files,
        Rail::Connections,
        Rail::Terminal,
        Rail::Health,
        Rail::Logs,
        Rail::Tunnels,
        Rail::Keys,
        Rail::Snippets,
        Rail::Audit,
        Rail::Settings,
    ];

    pub fn view(self) -> Option<Workspace> {
        Some(match self {
            Rail::Files => Workspace::Files,
            Rail::Connections => Workspace::Connections,
            Rail::Health => Workspace::Health(HealthSection::Overview),
            Rail::Logs => Workspace::Logs,
            Rail::Keys => Workspace::Keys,
            Rail::Snippets => Workspace::Snippets,
            Rail::Audit => Workspace::Audit,
            Rail::Settings => Workspace::Settings,
            Rail::Terminal | Rail::Tunnels => return None,
        })
    }

    pub fn shows(self, workspace: Workspace) -> bool {
        match (self, workspace) {
            (Rail::Health, Workspace::Health(_)) => true,
            _ => self.view() == Some(workspace),
        }
    }

    pub fn action(self) -> Option<Action> {
        Some(match self {
            Rail::Files => Action::ShowFiles,
            Rail::Connections => Action::ShowConnections,
            Rail::Terminal => return None,
            Rail::Health => Action::ShowHealth,
            Rail::Logs => Action::ShowLogs,
            Rail::Tunnels => Action::ShowTunnels,
            Rail::Keys => Action::ShowKeys,
            Rail::Snippets => Action::ShowSnippets,
            Rail::Audit => Action::ShowAudit,
            Rail::Settings => Action::Settings,
        })
    }

    pub fn title(self) -> String {
        i18n::text(match self {
            Rail::Files => "gui.rail.files",
            Rail::Connections => "gui.rail.connections",
            Rail::Terminal => "gui.rail.terminal",
            Rail::Health => "gui.rail.health",
            Rail::Logs => "gui.rail.logs",
            Rail::Tunnels => "gui.rail.tunnels",
            Rail::Keys => "gui.rail.keys",
            Rail::Snippets => "gui.rail.snippets",
            Rail::Audit => "gui.rail.audit",
            Rail::Settings => "gui.rail.settings",
        })
    }

    fn icon(self) -> Icon {
        match self {
            Rail::Files => Icon::RailFiles,
            Rail::Connections => Icon::RailConnections,
            Rail::Terminal => Icon::RailTerminal,
            Rail::Health => Icon::RailHealth,
            Rail::Logs => Icon::RailLogs,
            Rail::Tunnels => Icon::RailTunnels,
            Rail::Keys => Icon::RailKeys,
            Rail::Snippets => Icon::RailSnippets,
            Rail::Audit => Icon::RailAudit,
            Rail::Settings => Icon::RailSettings,
        }
    }
}

fn labeled<'a>(app: &'a App, rail: Rail, selected: bool) -> Element<'a, Message> {
    let palette = *app.palette();
    let mark = svg(crate::icons::handle(rail.icon(), palette.light)).width(ICON_SIZE).height(ICON_SIZE);
    let body = row![mark, label(rail.title(), palette.fg_bright)].spacing(SM).align_y(Alignment::Center);
    button_widget(container(body).center_y(Length::Fill).clip(true))
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(BUTTON_SIZE))
        .on_press(Message::RailChosen(rail))
        .style(move |_, status| nav_face(&palette, selected, status))
        .into()
}

fn item<'a>(app: &'a App, rail: Rail) -> Element<'a, Message> {
    let palette = app.palette();
    let hint = with_keys(app.shortcuts(), rail.title(), rail.action().unwrap_or(Action::Terminal));
    let selected = rail.shows(app.workspace());
    let button = if rail_width(app.window_size().width) > RAIL_WIDTH {
        labeled(app, rail, selected)
    } else {
        icon_button(rail.icon(), ICON_SIZE, BUTTON_SIZE, selected, Some(Message::RailChosen(rail)), palette)
    };
    hinted(button, hint, tooltip::Position::Right, palette)
}

fn logo<'a>(app: &'a App) -> Element<'a, Message> {
    static HANDLE: OnceLock<svg::Handle> = OnceLock::new();
    let palette = app.palette();
    let mark = svg(HANDLE.get_or_init(|| svg::Handle::from_memory(LOGO)).clone()).width(LOGO_SIZE).height(LOGO_SIZE);
    iced::widget::button(container(mark).center(Length::Fixed(BUTTON_SIZE)))
        .padding(0)
        .on_press(Message::RailChosen(Rail::Files))
        .style(flat(palette, palette.fg, true))
        .into()
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let mut items = column![logo(app)].spacing(XS).align_x(Alignment::Center);
    for rail in Rail::ALL {
        if rail == Rail::Settings {
            items = items.push(space().height(Length::Fill));
        }
        items = items.push(item(app, rail));
    }
    let width = rail_width(app.window_size().width);
    let side = if width > RAIL_WIDTH { SM } else { 0.0 };
    container(items)
        .padding([TIGHT, side])
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .style(filled(app.palette().window))
        .into()
}

#[cfg(test)]
mod tests;

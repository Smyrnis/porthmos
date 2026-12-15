use std::sync::OnceLock;

use iced::widget::{button as button_widget, column, container, row, scrollable, space, svg, tooltip};
use iced::{Alignment, Border, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;

use super::button::{flat, hinted, icon_button, nav_face, with_keys};
use super::spacing::{SM, XS};
use super::{bold_label, filled, radius};
use crate::app::{App, Message, PanelSide};
use crate::geometry::{HAIRLINE, RAIL_WIDTH};
use crate::icons::Icon;
use crate::shortcuts::Action;
use crate::theme::Palette;
use crate::workspace::Workspace;

const ICON_SIZE: f32 = 18.0;
const BUTTON_SIZE: f32 = 36.0;
const CONNECTION_SIZE: f32 = 32.0;
const LOGO_SIZE: f32 = 26.0;
const MARK_WIDTH: f32 = 2.0;
const DOT_SIZE: f32 = 7.0;
const DIVIDER_WIDTH: f32 = 24.0;
const LOGO: &[u8] = include_bytes!("../../../../assets/icon/porthmos.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    Files,
    Connections,
    Server,
    Activity,
    Settings,
}

impl Rail {
    pub const ALL: [Rail; 5] = [Rail::Files, Rail::Connections, Rail::Server, Rail::Activity, Rail::Settings];

    pub fn of(workspace: Workspace) -> Option<Rail> {
        Some(match workspace {
            Workspace::Files => Rail::Files,
            Workspace::Connections | Workspace::Tunnels | Workspace::Keys => Rail::Connections,
            Workspace::Health(_) | Workspace::Logs | Workspace::Snippets => Rail::Server,
            Workspace::Transfers | Workspace::Audit => Rail::Activity,
            Workspace::Settings => Rail::Settings,
            Workspace::Feature(_, group) => match group {
                crate::features::RailGroup::Connections => Rail::Connections,
                crate::features::RailGroup::Server => Rail::Server,
                crate::features::RailGroup::Activity => Rail::Activity,
            },
            Workspace::Search => return None,
        })
    }

    pub fn action(self) -> Action {
        match self {
            Rail::Files => Action::ShowFiles,
            Rail::Connections => Action::ShowConnections,
            Rail::Server => Action::ShowHealth,
            Rail::Activity => Action::ShowActivity,
            Rail::Settings => Action::Settings,
        }
    }

    pub fn title(self) -> String {
        i18n::text(match self {
            Rail::Files => "gui.rail.files",
            Rail::Connections => "gui.rail.connections",
            Rail::Server => "gui.rail.server",
            Rail::Activity => "gui.rail.activity",
            Rail::Settings => "gui.rail.settings",
        })
    }

    fn icon(self) -> Icon {
        match self {
            Rail::Files => Icon::RailFiles,
            Rail::Connections => Icon::RailConnections,
            Rail::Server => Icon::RailHealth,
            Rail::Activity => Icon::RailTunnels,
            Rail::Settings => Icon::RailSettings,
        }
    }
}

pub fn initials(name: &str) -> String {
    let words: Vec<&str> =
        name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let letters: String = match words.as_slice() {
        [] => name.chars().take(2).collect(),
        [only] => only.chars().take(2).collect(),
        [first, second, ..] => first.chars().take(1).chain(second.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

fn marked<'a>(body: Element<'a, Message>, selected: bool, palette: &Palette) -> Element<'a, Message> {
    let color = if selected { palette.accent } else { palette.window };
    let bar = container(space()).width(Length::Fixed(MARK_WIDTH)).height(Length::Fixed(BUTTON_SIZE));
    row![bar.style(filled(color)), container(body).center_x(Length::Fill), space().width(Length::Fixed(MARK_WIDTH))]
        .width(Length::Fixed(RAIL_WIDTH))
        .align_y(Alignment::Center)
        .into()
}

fn item<'a>(app: &'a App, rail: Rail) -> Element<'a, Message> {
    let palette = app.palette();
    let hint = with_keys(app.shortcuts(), rail.title(), rail.action());
    let selected = Rail::of(app.workspace()) == Some(rail);
    let button = icon_button(rail.icon(), ICON_SIZE, BUTTON_SIZE, selected, Some(Message::RailChosen(rail)), palette);
    marked(hinted(button, hint, tooltip::Position::Right, palette), selected, palette)
}

fn computer<'a>(app: &'a App) -> Element<'a, Message> {
    let palette = app.palette();
    let selected = app.workspace().shows_files() && app.active_side() == PanelSide::Local;
    let button = icon_button(Icon::Computer, ICON_SIZE, BUTTON_SIZE, selected, Some(Message::ComputerChosen), palette);
    hinted(button, tr("This computer"), tooltip::Position::Right, palette)
}

fn square<'a>(color: iced::Color, width: f32, height: f32) -> iced::widget::Container<'a, Message> {
    container(space()).width(Length::Fixed(width)).height(Length::Fixed(height)).style(filled(color))
}

fn connection<'a>(app: &'a App, index: usize, name: String, healthy: bool, active: bool) -> Element<'a, Message> {
    let palette = *app.palette();
    let tier = app.manager().entries().iter().find(|entry| entry.name == name).and_then(|entry| entry.tier());
    let production = tier == Some(porthmos_core::EnvironmentTier::Prod);
    let status = if healthy { palette.ok } else { palette.err };
    let letters = container(bold_label(initials(&name), palette.fg_bright)).center(Length::Fill);
    let dot = container(square(status, DOT_SIZE, DOT_SIZE))
        .width(Length::Fill)
        .align_x(alignment::Horizontal::Right)
        .padding(XS);
    let foot = if production { palette.warn } else { iced::Color::TRANSPARENT };
    let line = container(square(foot, CONNECTION_SIZE, MARK_WIDTH)).height(Length::Fill).align_bottom(Length::Fill);
    let face = iced::widget::stack![letters, dot, line];
    let button = button_widget(face)
        .padding(0)
        .width(Length::Fixed(CONNECTION_SIZE))
        .height(Length::Fixed(CONNECTION_SIZE))
        .on_press(Message::TabClicked(index))
        .style(move |_, status| {
            let style = nav_face(&palette, active, status);
            let color = if active { palette.accent } else { palette.line_strong };
            button_widget::Style { border: Border { color, width: HAIRLINE, radius: radius::CONTROL.into() }, ..style }
        });
    let mut hint = name;
    if !healthy {
        hint = format!("! {hint}");
    }
    if let Some(tier) = tier {
        hint = format!("{hint} \u{b7} {}", super::environment::chip_text(tier));
    }
    hinted(button.into(), hint, tooltip::Position::Right, &palette)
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
    let palette = app.palette();
    let mut top = column![logo(app)].spacing(XS).align_x(Alignment::Center);
    for rail in Rail::ALL.into_iter().filter(|rail| *rail != Rail::Settings) {
        top = top.push(item(app, rail));
    }
    let divider = container(space()).width(Length::Fixed(DIVIDER_WIDTH)).height(Length::Fixed(HAIRLINE));
    let divider = divider.style(filled(palette.line_strong));
    let mut open = column![computer(app)].spacing(SM).align_x(Alignment::Center);
    let hidden = app.workspace().shows_files() && app.shown_side() == Some(PanelSide::Local);
    for (index, tab) in app.sessions().names().into_iter().enumerate() {
        open = open.push(connection(app, index, tab.name, tab.healthy, tab.active && !hidden));
    }
    let add = icon_button(Icon::Add, ICON_SIZE, BUTTON_SIZE, false, Some(Message::ManagerToggled), palette);
    open = open.push(hinted(add, tr("Open a connection"), tooltip::Position::Right, palette));
    let open = scrollable(container(open).center_x(Length::Fill))
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()))
        .height(Length::Fill);
    let items = column![top, divider, open, item(app, Rail::Settings)].spacing(SM).align_x(Alignment::Center);
    container(items)
        .padding([SM, 0.0])
        .width(Length::Fixed(RAIL_WIDTH))
        .height(Length::Fill)
        .style(filled(palette.window))
        .into()
}

#[cfg(test)]
mod tests;

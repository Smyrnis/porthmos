pub mod agent;
pub mod audit;
pub mod button;
pub mod checkbox;
pub mod connection_form;
pub mod connections;
pub mod containers;
mod context_menu;
pub mod docker;
mod drag_overlay;
pub mod drawer;
mod dropdown;
pub mod environment;
mod file_list;
pub mod format;
mod header;
pub mod health;
pub mod history;
mod import_review;
mod import_source;
mod input;
pub mod keys;
pub mod lock;
pub mod logs;
mod modal;
pub mod palette;
mod path_bar;
pub mod ports;
pub mod preview;
pub mod rail;
mod scroll;
pub mod search;
pub mod server_header;
pub mod services;
pub mod settings;
mod side;
pub mod snippets;
pub mod status;
pub mod sync;
pub mod terminal_grid;
pub mod toolbar;
pub mod tools;
mod transfer_queue;
pub mod tunnel_list;

use porthmos_ui::SANS_SEMIBOLD;
use porthmos_ui::page_header::page_header;
pub use porthmos_ui::text::body as label;
use porthmos_ui::{elevation, spacing};
pub use porthmos_ui::{radius, text_fit};

use iced::widget::text::Wrapping;
use iced::widget::{column, container, mouse_area, opaque, responsive, row, space, stack};
use iced::{Background, Color, Element, Length};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;

use crate::app::{App, Message, PanelSide, Resize, offer_label};
use crate::geometry::{DRAWER_HANDLE, GAP, HAIRLINE};
use crate::panel::Panel;
use crate::theme::Palette;
use crate::workspace::{HealthSection, Workspace};
use spacing::{MD, SM};

#[cfg(test)]
pub fn modal_overlay(app: &App) -> Option<Element<'_, Message>> {
    modal::overlay(app)
}

pub fn wrapped_label<'a>(content: impl Into<String>, color: Color) -> iced::widget::Text<'a> {
    label(content, color).wrapping(Wrapping::Word).width(Length::Fill)
}

pub fn bold_label<'a>(content: impl Into<String>, color: Color) -> iced::widget::Text<'a> {
    label(content, color).font(SANS_SEMIBOLD)
}

pub fn dot<'a>(glyph: &'static str, color: Color) -> Element<'a, Message> {
    match glyph {
        "\u{25cf}" => porthmos_ui::status::status_mark(color, true),
        "\u{25cb}" => porthmos_ui::status::status_mark(color, false),
        other => label(other, color).into(),
    }
}

pub fn page_title<'a>(title: String, palette: &Palette) -> Element<'a, Message> {
    porthmos_ui::text::title(title, palette.fg_bright).wrapping(Wrapping::Word).into()
}

pub fn filled<'a>(color: Color) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    move |_| container::Style { background: Some(Background::Color(color)), ..container::Style::default() }
}

pub fn floating<'a>(palette: &Palette) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    let style = elevation::floating(elevation::Level::Elevated, radius::FLOATING, palette);
    move |_| style
}

pub const SCRIM_ALPHA: f32 = 0.6;

pub fn scrim_color(palette: &Palette) -> Color {
    palette.bg.scale_alpha(SCRIM_ALPHA)
}

pub fn scrim<'a>(palette: &Palette) -> container::Container<'a, Message> {
    container(space()).width(Length::Fill).height(Length::Fill).style(filled(scrim_color(palette)))
}

pub fn hairline_across<'a>(palette: &Palette) -> Element<'a, Message> {
    container(space()).width(Length::Fill).height(Length::Fixed(1.0)).style(filled(palette.line)).into()
}

pub fn hairline_down<'a>(palette: &Palette) -> Element<'a, Message> {
    container(space()).width(Length::Fixed(1.0)).height(Length::Fill).style(filled(palette.line)).into()
}

pub fn blank(app: &App) -> Element<'_, Message> {
    container(space()).width(Length::Fill).height(Length::Fill).style(filled(app.palette().bg)).into()
}

pub fn panel_frame<'a>(palette: &Palette) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    let border = iced::Border { color: palette.line, width: HAIRLINE, radius: 0.0.into() };
    let ground = palette.bg;
    move |_| container::Style { background: Some(Background::Color(ground)), border, ..container::Style::default() }
}

fn files(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    if let Some(side) = app.shown_side() {
        return column![toolbar::bar(app), hairline_across(palette), panel(app, side)].into();
    }
    let panels = row![
        container(panel(app, PanelSide::Local)).width(Length::FillPortion(1)).height(Length::Fill),
        hairline_down(palette),
        container(panel(app, PanelSide::Remote)).width(Length::FillPortion(1)).height(Length::Fill),
    ]
    .height(Length::Fill);
    column![toolbar::bar(app), hairline_across(palette), panels].into()
}

fn titled<'a>(
    app: &'a App, title: String, summary: Option<String>, controls: Vec<Element<'a, Message>>,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    let palette = app.palette();
    let heading = page_header(title, summary, controls, palette);
    column![heading, hairline_across(palette), body].width(Length::Fill).height(Length::Fill).into()
}

pub fn server_summary(app: &App) -> Option<String> {
    let target = app.health_target()?;
    app.sessions().names().into_iter().find(|tab| tab.id == target).map(|tab| tab.name)
}

fn health_page(app: &App, section: HealthSection) -> Element<'_, Message> {
    let (controls, body) = match section {
        HealthSection::Overview => (health::controls(app), health::view(app)),
        HealthSection::Services => (services::controls(app), services::view(app)),
        HealthSection::Ports => (ports::controls(app), ports::view(app)),
        HealthSection::Containers => (containers::controls(app), containers::view(app)),
    };
    let summary = match section {
        HealthSection::Overview => app.health().snapshot().and_then(server_header::overview_summary),
        HealthSection::Services => app.services().snapshot().and_then(server_header::services_summary),
        HealthSection::Ports => app.ports().snapshot().and_then(server_header::ports_summary),
        HealthSection::Containers => server_summary(app),
    };
    let palette = app.palette();
    let heading = server_header::header(app, section.title(), summary, controls);
    column![heading, hairline_across(palette), body].width(Length::Fill).height(Length::Fill).into()
}

fn workspace(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let mut content = column![];
    let body = match app.workspace() {
        Workspace::Files => files(app),
        Workspace::Connections => connections::view(app),
        Workspace::Settings => settings::page(app).unwrap_or_else(|| blank(app)),
        Workspace::Search => search::page(app).unwrap_or_else(|| blank(app)),
        Workspace::Tunnels => {
            let title = side::page_title(Workspace::Tunnels);
            titled(app, title, tunnel_list::summary(app), tunnel_list::controls(app), tunnel_list::view(app))
        }
        Workspace::Transfers => {
            let title = side::page_title(Workspace::Transfers);
            let body = column![
                container(transfer_queue::view(app)).height(Length::Fill),
                hairline_across(app.palette()),
                history::page(app),
            ];
            titled(app, title, app.transfer_summary(), Vec::new(), body.into())
        }
        Workspace::Health(section) => health_page(app, section),
        Workspace::Logs => {
            let title = side::page_title(Workspace::Logs);
            titled(app, title, server_summary(app), Vec::new(), logs::view(app))
        }
        Workspace::Keys => {
            let title = side::page_title(Workspace::Keys);
            titled(app, title, None, keys::controls(app), keys::view(app))
        }
        Workspace::Snippets => {
            let title = side::page_title(Workspace::Snippets);
            titled(app, title, None, snippets::controls(app), snippets::view(app))
        }
        Workspace::Audit => {
            let title = side::page_title(Workspace::Audit);
            titled(app, title, None, audit::controls(app), audit::view(app))
        }
        Workspace::Feature(id, _) => match app.features().page(id, app.palette()) {
            Some(page) => {
                let controls = page.controls.into_iter().map(|control| control.map(Message::Feature)).collect();
                titled(app, page.title, page.summary, controls, page.body.map(Message::Feature))
            }
            None => blank(app),
        },
    };
    content = content.push(container(body).width(Length::Fill).height(Length::Fill).clip(true));
    if app.workspace().shows_bottom_panel()
        && let Some(drawer) = drawer::view(app)
    {
        let handle = mouse_area(container(hairline_across(palette)).height(DRAWER_HANDLE).center_y(DRAWER_HANDLE))
            .on_press(Message::ResizeStarted(Resize::Drawer))
            .interaction(iced::mouse::Interaction::ResizingVertically);
        content = content.push(handle).push(drawer);
    }
    container(content).padding(HAIRLINE).width(Length::Fill).height(Length::Fill).style(panel_frame(palette)).into()
}

pub fn root(app: &App) -> Element<'_, Message> {
    if app.locked() {
        return lock::screen(app);
    }
    let palette = app.palette();
    let frame = app.frame();
    let top = iced::Padding { top: GAP, ..iced::Padding::ZERO };
    let mut body = row![rail::bar(app)].height(Length::Fill);
    if frame.side > 0.0 {
        body = body.push(side::panel(app, frame.side));
    }
    body = body.push(container(workspace(app)).padding(top).width(Length::Fill));
    let agent = agent::panel(app);
    let gap: Element<Message> = if agent.is_some() {
        mouse_area(space().width(Length::Fixed(GAP)).height(Length::Fill))
            .on_press(Message::ResizeStarted(Resize::Agent))
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .into()
    } else {
        space().width(Length::Fixed(GAP)).into()
    };
    body = body.push(gap);
    if let Some(agent) = agent {
        body = body.push(container(agent).padding(top)).push(space().width(Length::Fixed(GAP)));
    }
    let page = column![body, status::bar(app)];
    let page = container(page).width(Length::Fill).height(Length::Fill).style(filled(palette.window));
    let mut layers = stack![page];
    if let Some(list) = path_bar::candidates(app) {
        layers = layers.push(list);
    }
    if let Some(tool) = tools::overlay(app) {
        layers = layers.push(opaque(tool));
    }
    if app.more_open() {
        layers = layers.push(opaque(toolbar::more_menu(app)));
    }
    if let Some(menu) = context_menu::overlay(app) {
        layers = layers.push(opaque(menu));
    }
    if let Some(dialog) = connection_form::dialog(app) {
        layers = layers.push(opaque(dialog));
    }
    if let Some(dialog) = modal::overlay(app) {
        layers = layers.push(opaque(dialog));
    }
    if let Some(hint) = drag_overlay::hint(app) {
        layers = layers.push(hint);
    }
    mouse_area(layers).on_move(Message::PointerMoved).into()
}

fn panel(app: &App, side: PanelSide) -> Element<'_, Message> {
    let palette = app.palette();
    let hovered = app.drop_target().is_some_and(|hit| hit.side == side && hit.row.is_none());
    let bar = if hovered { palette.accent } else { palette.bg };
    let body = responsive(move |size| match panel_of(app, side) {
        Some(panel) => populated(app, side, panel, size),
        None => no_connection(app, side),
    });
    row![container(space()).width(Length::Fixed(2.0)).height(Length::Fill).style(filled(bar)), body].into()
}

fn panel_of(app: &App, side: PanelSide) -> Option<&Panel> {
    match side {
        PanelSide::Local => Some(&app.local().panel),
        PanelSide::Remote => app.right_panel(),
    }
}

fn populated<'a>(app: &'a App, side: PanelSide, panel: &'a Panel, size: iced::Size) -> Element<'a, Message> {
    let palette = app.palette();
    let shown = file_list::columns(size.width);
    column![
        path_bar::bar(app, side, panel, size.width),
        hairline_across(palette),
        header::columns(side, panel, shown, palette),
        hairline_across(palette),
        file_list::list(app, side, panel, shown, size),
        hairline_across(palette),
        status::panel_line(app, side, panel, file_list::line_cells(size.width)),
    ]
    .into()
}

fn no_connection<'a>(app: &App, side: PanelSide) -> Element<'a, Message> {
    let palette = app.palette();
    let mut content = column![label(tr("No connection"), palette.fg_dim)].spacing(MD).align_x(iced::Alignment::Center);
    let offered = side == PanelSide::Remote && !app.reopen_offer().is_empty();
    if offered {
        let offer = offer_label(app.reopen_offer());
        content =
            content.push(button::text_button(&offer, Some(Message::ReopenPressed), button::Look::Primary, palette));
    }
    content = content.push(saved_connections(app, offered));
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

pub fn quick_look(index: usize, offered: bool) -> button::Look {
    if index == 0 && !offered { button::Look::Primary } else { button::Look::Normal }
}

fn saved_connections<'a>(app: &App, offered: bool) -> Element<'a, Message> {
    let palette = app.palette();
    let names = app.quick_connections();
    if names.is_empty() {
        return column![
            label(tr("No saved connections yet"), palette.fg_dim),
            button::text_button(
                &tr("Add a connection"),
                Some(Message::ManagerAddPressed),
                button::Look::Primary,
                palette
            ),
        ]
        .spacing(SM)
        .align_x(iced::Alignment::Center)
        .into();
    }
    let mut list = column![label(tr("Connect to"), palette.fg_dim)].spacing(SM).align_x(iced::Alignment::Center);
    for (index, name) in names.into_iter().enumerate() {
        let press = Message::QuickConnectPressed(name.clone());
        list = list.push(button::text_button(&name, Some(press), quick_look(index, offered), palette));
    }
    let hidden = app.quick_connections_hidden();
    if hidden > 0 {
        let more = i18n::text_with("gui.connect.more", &[("count", &hidden.to_string())]);
        list = list.push(button::text_button(&more, Some(Message::ManagerToggled), button::Look::Normal, palette));
    }
    list.into()
}

#[cfg(test)]
mod tests;

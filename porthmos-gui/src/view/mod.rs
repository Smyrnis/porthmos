pub mod agent;
pub mod button;
pub mod checkbox;
mod connection_form;
pub mod connections;
pub mod containers;
mod context_menu;
mod drag_overlay;
pub mod drawer;
mod dropdown;
pub mod environment;
mod file_list;
pub mod format;
mod header;
pub mod health;
mod import_review;
mod import_source;
mod input;
pub mod keys;
pub mod logs;
mod modal;
pub mod palette;
mod path_bar;
pub mod ports;
pub mod preview;
pub mod radius;
mod scroll;
pub mod search;
pub mod services;
pub mod settings;
pub mod snippets;
mod spacing;
mod status;
pub mod sync;
mod tabs;
pub mod terminal_grid;
pub mod text_fit;
pub mod toolbar;
pub mod tools;
mod transfer_column;
mod transfer_queue;
pub mod tunnel_list;

use iced::widget::text::Wrapping;
use iced::widget::{column, container, mouse_area, responsive, row, space, stack, text};
use iced::{Background, Color, Element, Font, Length, font};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;

use crate::app::{App, Message, PanelSide, offer_label};
use crate::panel::Panel;
use crate::theme::Palette;

#[cfg(test)]
pub fn modal_overlay(app: &App) -> Option<Element<'_, Message>> {
    modal::overlay(app)
}

pub const BOLD: Font = Font { weight: font::Weight::Bold, ..Font::DEFAULT };

pub fn label<'a>(content: impl Into<String>, color: Color) -> iced::widget::Text<'a> {
    text(content.into()).size(file_list::TEXT_SIZE).font(Font::DEFAULT).color(color).wrapping(Wrapping::None)
}

pub fn wrapped_label<'a>(content: impl Into<String>, color: Color) -> iced::widget::Text<'a> {
    text(content.into()).size(file_list::TEXT_SIZE).font(Font::DEFAULT).color(color).width(Length::Fill)
}

pub fn bold_label<'a>(content: impl Into<String>, color: Color) -> iced::widget::Text<'a> {
    label(content, color).font(BOLD)
}

const PAGE_TITLE_SIZE: f32 = 20.0;

pub fn page_title<'a>(title: String, palette: &Palette) -> Element<'a, Message> {
    let font = Font { weight: font::Weight::Semibold, ..Font::DEFAULT };
    text(title).size(PAGE_TITLE_SIZE).font(font).color(palette.fg_bright).into()
}

pub fn filled<'a>(color: Color) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    move |_| container::Style { background: Some(Background::Color(color)), ..container::Style::default() }
}

pub fn floating<'a>(palette: &Palette) -> impl Fn(&iced::Theme) -> container::Style + 'a {
    let border = iced::Border { color: palette.line_strong, width: 1.0, radius: radius::CONTROL.into() };
    let surface = palette.surface;
    move |_| container::Style { background: Some(Background::Color(surface)), border, ..container::Style::default() }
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

pub fn root(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let panels = row![
        container(panel(app, PanelSide::Local)).width(Length::FillPortion(1)).height(Length::Fill),
        hairline_down(palette),
        transfer_column::bar(app),
        hairline_down(palette),
        container(panel(app, PanelSide::Remote)).width(Length::FillPortion(1)).height(Length::Fill),
    ]
    .height(Length::Fill);
    let mut files = column![toolbar::bar(app), hairline_across(palette), panels, hairline_across(palette)];
    if let Some(drawer) = drawer::view(app) {
        files = files.push(drawer).push(hairline_across(palette));
    }
    if app.queue().is_open() {
        files = files.push(transfer_queue::pane(app)).push(hairline_across(palette));
    }
    let files = files.width(Length::Fill).height(Length::Fill);
    let middle: Element<'_, Message> = match agent::panel(app) {
        Some(side) => row![files, hairline_down(palette), side].height(Length::Fill).into(),
        None => files.into(),
    };
    let page = column![tabs::strip(app), hairline_across(palette), middle, status::bar(app)];
    let page = container(page).width(Length::Fill).height(Length::Fill).style(filled(palette.bg));
    let mut layers = stack![page];
    if let Some(list) = path_bar::candidates(app) {
        layers = layers.push(list);
    }
    if let Some(tool) = tools::overlay(app) {
        layers = layers.push(tool);
    }
    if app.more_open() {
        layers = layers.push(toolbar::more_menu(app));
    }
    if let Some(menu) = context_menu::overlay(app) {
        layers = layers.push(menu);
    }
    if let Some(dialog) = modal::overlay(app) {
        layers = layers.push(dialog);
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
        header::rule(app.active_side() == side, palette),
        file_list::list(app, side, panel, shown, size),
        hairline_across(palette),
        status::panel_line(panel, palette, file_list::line_cells(size.width), app.filter_editing_side() == Some(side)),
    ]
    .into()
}

fn no_connection<'a>(app: &App, side: PanelSide) -> Element<'a, Message> {
    let palette = app.palette();
    let mut content = column![label(tr("No connection"), palette.fg_dim)].spacing(12).align_x(iced::Alignment::Center);
    if side == PanelSide::Remote && !app.reopen_offer().is_empty() {
        let offer = offer_label(app.reopen_offer());
        content =
            content.push(button::text_button(&offer, Some(Message::ReopenPressed), button::Look::Primary, palette));
    }
    content = content.push(saved_connections(app));
    container(content).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill).into()
}

fn saved_connections<'a>(app: &App) -> Element<'a, Message> {
    let palette = app.palette();
    let names = app.quick_connections();
    if names.is_empty() {
        return column![
            label(tr("No saved connections yet"), palette.fg_dim),
            button::text_button(&tr("Add a connection"), Some(Message::ManagerToggled), button::Look::Primary, palette),
        ]
        .spacing(8)
        .align_x(iced::Alignment::Center)
        .into();
    }
    let mut list = column![label(tr("Connect to"), palette.fg_dim)].spacing(6).align_x(iced::Alignment::Center);
    for name in names {
        let press = Message::QuickConnectPressed(name.clone());
        list = list.push(button::text_button(&name, Some(press), button::Look::Normal, palette));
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

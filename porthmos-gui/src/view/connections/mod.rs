use crate::view::spacing::{MD, SM, SNUG, TIGHT, XXS};
use iced::widget::{column, container, mouse_area, row, scrollable, space, stack, svg, text_input, tooltip};
use iced::{Alignment, Element, Length};
use porthmos_core::ConnectionState;
use porthmos_core::connections_tree::TreeRow;
use porthmos_core::i18n::label as tr;
use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_ui::SANS;

use super::button::{Look, flat, hinted, icon_button, text_button};
use super::text_fit::fit;
use super::{bold_label, filled, hairline_across, label, page_title, wrapped_label};
use crate::app::{App, Message};
use crate::bookmarks::row_text;
use crate::connections::{Screen, details_lines};
use crate::geometry::ROW_HEIGHT;
use crate::icons::{self, Icon};
use crate::theme::Palette;

const MARGIN: f32 = 16.0;
const INDENT: f32 = 16.0;
const ICON_SIZE: f32 = 16.0;
const LABEL_WIDTH: f32 = 104.0;
const HEADER_ICON: f32 = 16.0;
const HEADER_BUTTON: f32 = 24.0;
const BOOKMARK_ROWS: f32 = 5.0;
const BOOKMARK_CELLS: usize = 28;
const FORM_PAGE_WIDTH: f32 = 560.0;
const REVIEW_PAGE_WIDTH: f32 = 860.0;

pub fn group_text(name: &str, count: usize) -> String {
    format!("{name} ({count})")
}

pub fn empty_hint(matches: usize, filtering: bool) -> Option<String> {
    match (matches, filtering) {
        (0, true) => Some(tr("No connections match")),
        (0, false) => Some(tr("No saved connections. Click Add to create one.")),
        _ => None,
    }
}

pub fn button<'a>(palette: &Palette) -> Element<'a, Message> {
    let plus = iced::widget::button(label("＋", palette.fg_bright))
        .padding([TIGHT, MD])
        .on_press(Message::ManagerToggled)
        .style(flat(palette, palette.fg_bright, true));
    hinted(plus.into(), tr("Connections"), tooltip::Position::Left, palette)
}

fn group_row<'a>(
    app: &App, row_index: usize, path: &str, name: &str, depth: usize, count: usize, expanded: bool,
) -> Element<'a, Message> {
    let palette = app.palette();
    let selected = app.manager().selected_row() == Some(row_index);
    let chevron = if expanded { "▾" } else { "▸" };
    let line = row![
        space().width(Length::Fixed(depth as f32 * INDENT)),
        label(chevron, palette.fg_muted).width(Length::Fixed(16.0)),
        svg(icons::handle(Icon::Folder, palette.light)).width(ICON_SIZE).height(ICON_SIZE),
        space().width(Length::Fixed(6.0)),
        bold_label(group_text(name, count), palette.fg_bright),
    ]
    .align_y(Alignment::Center);
    let background = if selected { palette.row_focus } else { iced::Color::TRANSPARENT };
    let line = container(line)
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([0.0, SM])
        .style(filled(background));
    mouse_area(line).on_press(Message::ManagerGroupToggled(path.to_string())).into()
}

fn connection_row<'a>(app: &'a App, row_index: usize, entry_index: usize, depth: usize) -> Element<'a, Message> {
    let palette = app.palette();
    let entry = &app.manager().entries()[entry_index];
    let selected = app.manager().selected_row() == Some(row_index);
    let orphan = entry.source.is_orphan_labels();
    let name_color = match (selected, orphan) {
        (_, true) => palette.fg_dim,
        (true, false) => palette.fg_focus,
        (false, false) => palette.fg,
    };
    let dot = match app.link_state(&entry.name) {
        ConnectionState::Connected => super::dot("\u{25cf}", palette.ok),
        ConnectionState::Connecting => super::dot("\u{25cf}", palette.accent),
        ConnectionState::Lost => super::dot("\u{25cf}", palette.err),
        ConnectionState::Disconnected => super::dot(" ", palette.fg_dim),
    };
    let name = if orphan { format!("⚠ {}", entry.name) } else { entry.name.clone() };
    let mut line = row![
        space().width(Length::Fixed(8.0 + depth as f32 * INDENT)),
        container(dot).width(Length::Fixed(14.0)),
        container(label(name, name_color)).width(Length::Fill).clip(true),
    ]
    .align_y(Alignment::Center);
    if let Some(tier) = entry.tier() {
        line = line.push(container(super::environment::badge(tier, palette)).padding([0.0, TIGHT]));
    }
    let background = if selected { palette.row_focus } else { iced::Color::TRANSPARENT };
    let line =
        container(line).width(Length::Fill).height(Length::Fixed(ROW_HEIGHT)).clip(true).style(filled(background));
    mouse_area(line)
        .on_press(Message::ManagerRowPressed(row_index))
        .on_double_click(Message::ManagerRowActivated(row_index))
        .into()
}

fn starts_ungrouped_section(rows: &[TreeRow], index: usize) -> bool {
    let is_top_level_connection = |row: &TreeRow| matches!(row, TreeRow::Connection { depth: 0, .. });
    rows.get(index).is_some_and(is_top_level_connection)
        && !rows[..index].iter().any(is_top_level_connection)
        && rows[..index].iter().any(|row| matches!(row, TreeRow::Group { .. }))
}

fn tree<'a>(app: &'a App) -> Element<'a, Message> {
    let palette = app.palette();
    let manager = app.manager();
    let rows = manager.rows();
    let filtering = !manager.filter().trim().trim_start_matches('#').trim().is_empty();
    if let Some(hint) = empty_hint(manager.match_count(), filtering) {
        return container(label(hint, palette.fg_dim)).padding(MD).into();
    }
    let mut lines = column![];
    for (index, tree_row) in rows.iter().enumerate() {
        if starts_ungrouped_section(&rows, index) {
            lines = lines
                .push(container(label(tr("Ungrouped"), palette.fg_dim)).padding([TIGHT, SNUG]).width(Length::Fill));
        }
        lines = lines.push(match tree_row {
            TreeRow::Group { path, name, depth, count, expanded } => {
                group_row(app, index, path, name, *depth, *count, *expanded)
            }
            TreeRow::Connection { index: entry, depth } => connection_row(app, index, *entry, *depth),
        });
    }
    scrollable(lines).style(crate::view::scroll::style(palette)).width(Length::Fill).height(Length::Fill).into()
}

fn header_button<'a>(icon: Icon, title: String, press: Message, palette: &Palette) -> Element<'a, Message> {
    let button = icon_button(icon, HEADER_ICON, HEADER_BUTTON, false, Some(press), palette);
    hinted(button, title, tooltip::Position::Bottom, palette)
}

fn bookmark_row<'a>(app: &App, index: usize, name: &str, place: String) -> Element<'a, Message> {
    let palette = app.palette();
    let line = row![
        svg(icons::handle(Icon::Folder, palette.light)).width(ICON_SIZE).height(ICON_SIZE),
        label(fit(name, BOOKMARK_CELLS), palette.fg_muted),
    ]
    .spacing(TIGHT)
    .align_y(Alignment::Center);
    let press = iced::widget::button(container(line).clip(true).center_y(Length::Fill))
        .padding([0.0, SM])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .on_press(Message::SideBookmarkChosen(index))
        .style(flat(palette, palette.fg_muted, true));
    hinted(press.into(), place, tooltip::Position::Right, palette)
}

fn bookmarks<'a>(app: &App) -> Option<Element<'a, Message>> {
    let items = app.bookmarks();
    if items.is_empty() {
        return None;
    }
    let rows = column(items.iter().enumerate().map(|(index, bookmark)| {
        let (name, place) = row_text(bookmark);
        bookmark_row(app, index, &name, place)
    }));
    let list = scrollable(rows).style(crate::view::scroll::style(app.palette())).height(Length::Shrink);
    let title = container(bold_label(tr("Bookmarks"), app.palette().fg_muted)).padding([TIGHT, SNUG]);
    Some(column![title, container(list).max_height(BOOKMARK_ROWS * ROW_HEIGHT)].into())
}

pub fn side(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let header = row![
        container(bold_label(tr("Connections"), palette.fg_muted)).width(Length::Fill).clip(true),
        header_button(Icon::Add, tr("Add a connection"), Message::ManagerAddPressed, palette),
        header_button(Icon::Import, tr("Import\u{2026}"), Message::ImportPressed, palette),
    ]
    .spacing(XXS)
    .align_y(Alignment::Center);
    let filter = text_input(&tr("Filter connections"), app.manager().filter())
        .style(crate::view::input::style(palette))
        .id(App::filter_input_id())
        .on_input(Message::ManagerFilterTyped)
        .on_submit(Message::ManagerConnect)
        .size(porthmos_ui::text::BODY)
        .font(SANS);
    let list: Element<'_, Message> = match super::side::empty_text(app.manager().entries().len()) {
        Some(text) => container(wrapped_label(text, palette.fg_dim)).padding([TIGHT, SNUG]).height(Length::Fill).into(),
        None => container(tree(app)).height(Length::Fill).into(),
    };
    let mut content = column![
        container(header).padding([TIGHT, SNUG]),
        container(filter).padding([0.0, SM]),
        space().height(Length::Fixed(4.0)),
        list,
    ];
    if let Some(bookmarks) = bookmarks(app) {
        content = content.push(bookmarks);
    }
    content.into()
}

fn details_body<'a>(app: &'a App, entry: &'a ConnectionEntry) -> Element<'a, Message> {
    let palette = app.palette();
    let mut lines = column![].spacing(TIGHT);
    if entry.source == ConnectionSource::SshConfig {
        lines = lines.push(wrapped_label(tr("From ~/.ssh/config"), palette.fg_dim));
    }
    if entry.source.is_orphan_labels() {
        lines = lines.push(wrapped_label(tr("This host is not in ~/.ssh/config"), palette.fg_muted));
    } else {
        let protocol = app.protocol_name(&entry.protocol);
        for (name, value) in details_lines(entry, &protocol, app.link_state(&entry.name)) {
            lines = lines.push(
                row![label(name, palette.fg_dim).width(Length::Fixed(LABEL_WIDTH)), wrapped_label(value, palette.fg)]
                    .spacing(TIGHT),
            );
        }
    }
    lines.width(Length::Fill).into()
}

struct Page<'a> {
    title: String,
    tier: Option<porthmos_core::EnvironmentTier>,
    body: Element<'a, Message>,
    footer: Option<Element<'a, Message>>,
    width: f32,
}

fn details_page(app: &App) -> Page<'_> {
    let palette = app.palette();
    let Some(entry) = app.manager().selected_entry() else {
        return Page {
            title: tr("Connections"),
            tier: None,
            body: wrapped_label(tr("Select a connection to see its details"), palette.fg_dim).into(),
            footer: None,
            width: FORM_PAGE_WIDTH,
        };
    };
    let buttons = app.manager_buttons();
    let footer = row![
        text_button(&app.connect_label(), buttons.connect.then_some(Message::ManagerConnect), Look::Primary, palette),
        text_button(&tr("Edit"), buttons.edit.then_some(Message::ManagerEditPressed), Look::Normal, palette),
        text_button(&tr("Delete"), buttons.delete.then_some(Message::ManagerDeletePressed), Look::Normal, palette),
    ]
    .spacing(SM)
    .wrap();
    Page {
        title: entry.name.clone(),
        tier: entry.tier(),
        body: details_body(app, entry),
        footer: Some(footer.into()),
        width: FORM_PAGE_WIDTH,
    }
}

fn shown_page(app: &App) -> Page<'_> {
    let palette = app.palette();
    match app.screen() {
        Some(Screen::Form(state)) => {
            let (body, footer) = super::connection_form::form_body(app, state);
            Page {
                title: state.title().to_string(),
                tier: super::connection_form::chosen_tier(&state.fields()),
                body,
                footer: Some(footer),
                width: FORM_PAGE_WIDTH,
            }
        }
        Some(Screen::Labels(labels)) => {
            let (body, footer) = super::connection_form::labels_body(app, labels);
            Page {
                title: porthmos_core::i18n::text_with("gui.form.labels_for", &[("name", &labels.name)]),
                tier: porthmos_core::EnvironmentTier::parse(&labels.environment),
                body,
                footer: Some(footer),
                width: FORM_PAGE_WIDTH,
            }
        }
        Some(Screen::ImportSource(state)) => Page {
            title: tr("Import connections"),
            tier: None,
            body: super::import_source::body(state.source, &state.path, &state.error, state.waiting, palette),
            footer: Some(super::import_source::buttons(state.waiting, palette)),
            width: FORM_PAGE_WIDTH,
        },
        Some(Screen::ImportReview(view)) => Page {
            title: porthmos_core::i18n::text_with("gui.import.from", &[("source", view.source().label())]),
            tier: None,
            body: super::import_review::body(view, palette),
            footer: Some(super::import_review::buttons(view, palette)),
            width: REVIEW_PAGE_WIDTH,
        },
        _ => details_page(app),
    }
}

pub fn page(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let shown = shown_page(app);
    let mut header = row![page_title(shown.title, palette)].spacing(SM).align_y(Alignment::Center);
    if let Some(tier) = shown.tier {
        header = header.push(super::environment::badge(tier, palette));
    }
    let room = iced::Padding { right: MARGIN, ..iced::Padding::ZERO };
    let body = scrollable(container(shown.body).max_width(shown.width).padding(room))
        .style(crate::view::scroll::style(palette))
        .width(Length::Fill)
        .height(Length::Fill);
    let mut content = column![container(header).clip(true), body].spacing(MD);
    if let Some(footer) = shown.footer {
        content = content.push(hairline_across(palette)).push(footer);
    }
    let page = container(content).padding(MARGIN).width(Length::Fill).height(Length::Fill);
    match super::connection_form::password_prompt(app) {
        Some(prompt) => stack![page, prompt].into(),
        None => page.into(),
    }
}

#[cfg(test)]
mod tests;

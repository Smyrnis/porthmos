use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Element, Length, alignment};
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{Snippet, SnippetResult};
use porthmos_ui::{SANS, code_mono};

use super::button::{Look, compact_button, compact_toggle, flat, text_button};
use super::text_fit::fit;
use super::{bold_label, hairline_across, label, wrapped_label};
use crate::app::{App, Message};
use crate::shortcuts::Action;
use crate::snippets_view::{LineMark, OutputGroup, RunPhase, RunSummary, RunView, TargetRow, diff_lines};
use crate::theme::Palette;
use crate::view::spacing::{MD, SM, XS};

const ROW_HEIGHT: f32 = 28.0;
const NAME_WIDTH: f32 = 180.0;
const NAME_CELLS: usize = 24;
const TAG_WIDTH: f32 = 160.0;
const TAG_CELLS: usize = 20;
const COMMAND_CELLS: usize = 90;
const GLYPH_WIDTH: f32 = 20.0;
const CONNECTION_WIDTH: f32 = 180.0;
const CONNECTION_CELLS: usize = 24;
const STATUS_CELLS: usize = 48;
const ELAPSED_WIDTH: f32 = 70.0;
const OUTPUT_PADDING: f32 = 8.0;
const LIST_PORTION: u16 = 3;
const RESULT_PORTION: u16 = 2;
const MULTILINE_MARK: &str = "\u{2026}";

pub fn first_line(command: &str) -> String {
    let mut lines = command.lines();
    let first = lines.next().unwrap_or_default().to_string();
    if lines.next().is_some() { format!("{first}{MULTILINE_MARK}") } else { first }
}

pub fn phase_glyph(phase: &RunPhase) -> &'static str {
    match phase {
        RunPhase::Waiting => "\u{25cc}",
        RunPhase::Connecting | RunPhase::Running => "\u{25d0}",
        RunPhase::Done(result) if result.status == Some(0) => "\u{25cf}",
        RunPhase::Unsupported(_) | RunPhase::Cancelled => "\u{25cb}",
        RunPhase::Done(_)
        | RunPhase::TimedOut
        | RunPhase::ConnectFailed(_)
        | RunPhase::ConnectionLost
        | RunPhase::Failed(_) => "!",
    }
}

pub fn phase_color(phase: &RunPhase, palette: &Palette) -> Color {
    match phase {
        RunPhase::Waiting | RunPhase::Unsupported(_) | RunPhase::Cancelled => palette.fg_dim,
        RunPhase::Connecting | RunPhase::Running => palette.paused,
        RunPhase::Done(result) if result.status == Some(0) => palette.ok,
        RunPhase::Done(_)
        | RunPhase::TimedOut
        | RunPhase::ConnectFailed(_)
        | RunPhase::ConnectionLost
        | RunPhase::Failed(_) => palette.err,
    }
}

pub fn summary_text(summary: &RunSummary) -> String {
    let mut parts = Vec::new();
    for (count, key) in [
        (summary.ok, "gui.snippets.summary_ok"),
        (summary.failed, "gui.snippets.summary_failed"),
        (summary.skipped, "gui.snippets.summary_skipped"),
        (summary.running, "gui.snippets.summary_running"),
    ] {
        if count > 0 {
            parts.push(i18n::text_with(key, &[("count", &count.to_string())]));
        }
    }
    parts.join(", ")
}

pub fn elapsed_text(result: &SnippetResult) -> String {
    format!("{:.1} s", result.elapsed.as_secs_f64())
}

fn snippet_row<'a>(snippet: &'a Snippet, palette: &Palette) -> Element<'a, Message> {
    let tags = snippet.tags.iter().map(|tag| format!("#{tag}")).collect::<Vec<_>>().join(" ");
    let about = row![
        container(bold_label(fit(&snippet.name, NAME_CELLS), palette.fg_bright)).width(Length::Fixed(NAME_WIDTH)),
        container(label(fit(&tags, TAG_CELLS), palette.fg_muted)).width(Length::Fixed(TAG_WIDTH)),
        label(fit(&first_line(&snippet.command), COMMAND_CELLS), palette.fg_dim),
    ]
    .spacing(SM);
    let line = row![
        container(about).width(Length::Fill).clip(true),
        text_button(&tr("Run"), Some(Message::SnippetRunRequested(snippet.name.clone())), Look::Normal, palette),
        compact_button(&tr("Edit"), Some(Message::SnippetFormRequested(Some(snippet.name.clone()))), palette),
        compact_button(&tr("Delete"), Some(Message::SnippetDeleteRequested(snippet.name.clone())), palette),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    container(line)
        .padding([0.0, MD])
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .align_y(alignment::Vertical::Center)
        .clip(true)
        .into()
}

fn list<'a>(app: &'a App, palette: &Palette) -> Element<'a, Message> {
    let state = app.snippets();
    let message = if state.rows.is_empty() {
        Some(i18n::text("gui.snippets.empty"))
    } else if state.visible().is_empty() {
        Some(i18n::text("gui.snippets.no_match"))
    } else {
        None
    };
    if let Some(message) = message {
        return container(label(message, palette.fg_dim))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into();
    }
    let mut rows = column![];
    for (folder, members) in state.grouped() {
        if !folder.is_empty() {
            rows = rows.push(
                container(bold_label(fit(&folder, NAME_CELLS), palette.fg_muted)).padding([XS, MD]).width(Length::Fill),
            );
        }
        for snippet in members {
            rows = rows.push(snippet_row(snippet, palette));
        }
    }
    scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill).into()
}

fn output_block<'a>(
    title: String, content: &str, hidden: usize, color: Color, palette: &Palette,
) -> Element<'a, Message> {
    let mut block = column![label(title, palette.fg_dim)].spacing(XS);
    block = block.push(
        text(content.to_string())
            .size(porthmos_ui::text::BODY)
            .font(code_mono())
            .color(color)
            .wrapping(iced::widget::text::Wrapping::None),
    );
    if hidden > 0 {
        let note = i18n::text_with("gui.snippets.hidden", &[("count", &hidden.to_string())]);
        block = block.push(label(note, palette.fg_dim));
    }
    block.into()
}

fn expanded<'a>(row: &TargetRow, palette: &Palette) -> Option<Element<'a, Message>> {
    let RunPhase::Done(result) = &row.phase else {
        return None;
    };
    let mut blocks = column![].spacing(SM);
    if !result.stdout.is_empty() || result.stdout_hidden > 0 {
        blocks = blocks.push(output_block(tr("Output"), &result.stdout, result.stdout_hidden, palette.fg, palette));
    }
    if !result.stderr.is_empty() || result.stderr_hidden > 0 {
        blocks = blocks.push(output_block(tr("Errors"), &result.stderr, result.stderr_hidden, palette.err, palette));
    }
    if result.stdout.is_empty() && result.stderr.is_empty() {
        blocks = blocks.push(label(tr("No output"), palette.fg_dim));
    }
    Some(container(blocks).padding([XS, OUTPUT_PADDING + GLYPH_WIDTH]).width(Length::Fill).into())
}

fn target_row<'a>(target: &'a TargetRow, palette: &Palette) -> Element<'a, Message> {
    let color = phase_color(&target.phase, palette);
    let mut line = row![
        container(super::dot(phase_glyph(&target.phase), color)).width(Length::Fixed(GLYPH_WIDTH)),
        container(bold_label(fit(&target.connection, CONNECTION_CELLS), palette.fg_bright))
            .width(Length::Fixed(CONNECTION_WIDTH)),
        container(label(fit(&target.phase.status_text(), STATUS_CELLS), color)).width(Length::Fill),
    ]
    .spacing(SM)
    .align_y(Alignment::Center);
    if let RunPhase::Done(result) = &target.phase {
        line = line.push(label(elapsed_text(result), palette.fg_dim).width(Length::Fixed(ELAPSED_WIDTH)));
    }
    if target.phase.is_running() {
        line = line.push(compact_button(
            &tr("Stop"),
            Some(Message::SnippetRunCancelled(Some(target.connection.clone()))),
            palette,
        ));
    }
    let header = button(container(line).padding([0.0, MD]).height(Length::Fixed(ROW_HEIGHT)).clip(true))
        .padding(0)
        .width(Length::Fill)
        .style(flat(palette, palette.fg, true))
        .on_press(Message::SnippetRowToggled(target.connection.clone()));
    let mut block = column![header];
    if target.expanded
        && let Some(output) = expanded(target, palette)
    {
        block = block.push(output);
    }
    block.into()
}

pub fn marked_line(mark: LineMark, line: &str) -> String {
    let sign = match mark {
        LineMark::Same => ' ',
        LineMark::OnlyHere => '+',
        LineMark::Missing => '-',
    };
    format!("{sign} {line}")
}

pub fn group_title(group: &OutputGroup<'_>) -> String {
    let names = group.connections.join(", ");
    let status = RunPhase::Done(group.result.clone()).status_text();
    let values = [("names", names.as_str()), ("status", status.as_str())];
    i18n::plural_with("gui.snippets.group", group.connections.len(), &values)
}

fn group_block<'a>(group: &OutputGroup<'_>, base: Option<&SnippetResult>, palette: &Palette) -> Element<'a, Message> {
    let result = group.result;
    let mut block = column![wrapped_label(group_title(group), palette.fg_bright)].spacing(XS);
    match base.and_then(|base| diff_lines(&base.stdout, &result.stdout)) {
        Some(lines) => {
            for (mark, line) in lines {
                let color = if mark == LineMark::Same { palette.fg_dim } else { palette.fg_bright };
                block = block.push(
                    text(marked_line(mark, line))
                        .size(porthmos_ui::text::BODY)
                        .font(code_mono())
                        .color(color)
                        .wrapping(iced::widget::text::Wrapping::None),
                );
            }
        }
        None if !result.stdout.is_empty() => {
            block = block.push(output_block(tr("Output"), &result.stdout, result.stdout_hidden, palette.fg, palette));
        }
        None => {}
    }
    if !result.stderr.is_empty() {
        block = block.push(output_block(tr("Errors"), &result.stderr, result.stderr_hidden, palette.err, palette));
    }
    if result.stdout.is_empty() && result.stderr.is_empty() && base.is_none() {
        block = block.push(label(tr("No output"), palette.fg_dim));
    }
    block.into()
}

fn comparison<'a>(view: &'a RunView, palette: &Palette) -> Element<'a, Message> {
    let groups = view.groups();
    let mut blocks = column![].spacing(MD).padding([XS, MD]).width(Length::Fill);
    let verdict = if groups.len() == 1 { "gui.snippets.all_same" } else { "gui.snippets.differs" };
    blocks = blocks.push(wrapped_label(i18n::text(verdict), palette.fg_muted));
    if groups.iter().any(|group| group.result.stdout_hidden + group.result.stderr_hidden > 0) {
        blocks = blocks.push(wrapped_label(i18n::text("gui.snippets.compared_part"), palette.fg_dim));
    }
    let base = groups.first().map(|group| group.result);
    for (index, group) in groups.iter().enumerate() {
        blocks = blocks.push(group_block(group, base.filter(|_| index > 0), palette));
    }
    let missing = view.without_output();
    if !missing.is_empty() {
        let names = missing.join(", ");
        let note = i18n::text_with("gui.snippets.not_compared", &[("names", &names)]);
        blocks = blocks.push(wrapped_label(note, palette.fg_dim));
    }
    blocks.into()
}

fn result_panel<'a>(view: &'a RunView, palette: &Palette) -> Element<'a, Message> {
    let summary = view.summary();
    let title = i18n::text_with("gui.snippets.result_title", &[("name", &fit(&view.snippet, NAME_CELLS))]);
    let mut header = row![bold_label(title, palette.fg_bright), label(summary_text(&summary), palette.fg_muted)]
        .spacing(MD)
        .align_y(Alignment::Center);
    header = header.push(space().width(Length::Fill));
    if !view.finished() {
        header =
            header.push(text_button(&tr("Stop all"), Some(Message::SnippetRunCancelled(None)), Look::Normal, palette));
    }
    let comparing = view.comparing && view.comparable();
    let compare = view.comparable().then_some(Message::SnippetCompareToggled);
    header = header.push(compact_toggle(&tr("Compare output"), compare, comparing, palette));
    header = header.push(compact_button(&tr("Copy all"), Some(Message::SnippetCopyAll), palette));
    let rows: Element<'a, Message> = if comparing {
        comparison(view, palette)
    } else {
        column(view.rows.iter().map(|target| target_row(target, palette))).into()
    };
    column![
        hairline_across(palette),
        container(header).padding([SM, MD]).width(Length::Fill),
        scrollable(rows).style(super::scroll::style(palette)).width(Length::Fill).height(Length::Fill),
    ]
    .into()
}

pub fn controls(app: &App) -> Vec<Element<'_, Message>> {
    let palette = app.palette();
    let import = Some(Message::ActionRequested(Action::ImportSnippets));
    let export = (!app.snippets().rows.is_empty()).then_some(Message::ActionRequested(Action::ExportSnippets));
    let new = Some(Message::SnippetFormRequested(None));
    vec![
        text_button(&tr("Import\u{2026}"), import, Look::Normal, palette),
        text_button(&tr("Export\u{2026}"), export, Look::Normal, palette),
        text_button(&tr("New snippet\u{2026}"), new, Look::Primary, palette),
    ]
}

pub fn view(app: &App) -> Element<'_, Message> {
    let palette = app.palette();
    let state = app.snippets();
    let search = text_input(&tr("Search snippets"), &state.search)
        .style(crate::view::input::style(palette))
        .on_input(Message::SnippetSearchChanged)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .width(Length::Fill);
    let top = container(search).padding([SM, MD]).width(Length::Fill);
    let mut page = column![top, container(list(app, palette)).height(Length::FillPortion(LIST_PORTION))];
    if let Some(run) = &state.run {
        page = page.push(container(result_panel(run, palette)).height(Length::FillPortion(RESULT_PORTION)));
    }
    page.into()
}

#[cfg(test)]
mod tests;

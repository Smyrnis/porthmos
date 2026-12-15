use crate::view::spacing::{LG, MD, SM};
use porthmos_core::Caution;
use porthmos_ui::SANS;
use porthmos_ui::elevation::{Level, floating};
mod conflict;
mod edit_diff;
mod health;
mod key_generate;
mod key_import;
mod key_install;
mod key_use;
mod properties;
mod services;
mod snippet_form;
mod snippet_run;
mod sync_options;
mod tunnel_form;

use crate::view::radius;
use iced::widget::{checkbox, column, container, row, stack, text, text_input};
use iced::{Element, Length, alignment};
use porthmos_core::i18n::label as tr;

use super::button::{Look, text_button};
use super::{bold_label, label, wrapped_label};
use crate::app::{App, Message};
use crate::dialogs::{Dialog, Typed};
use crate::editing::waiting_notice;
use crate::modal::{DiffPane, Modal, delete_lines, edit_question_title, quit_text};
use crate::theme::Palette;
use crate::view::containers;
use crate::view::text_fit::fit;
use porthmos_core::edit::{EditChoice, EditQuestionKind, printable};
use porthmos_core::permissions::{mode_text, symbolic};

const DIALOG_WIDTH: f32 = 440.0;
const CONFLICT_WIDTH: f32 = 720.0;
const DIFF_WIDTH: f32 = 860.0;
const TUNNEL_WIDTH: f32 = 560.0;
const SNIPPET_WIDTH: f32 = 600.0;
const NAME_CELLS: usize = 60;

pub(super) fn button<'a>(title: &str, message: Message, palette: &Palette) -> Element<'a, Message> {
    text_button(title, Some(message), Look::Normal, palette)
}

fn primary_button<'a>(title: &str, message: Message, palette: &Palette) -> Element<'a, Message> {
    text_button(title, Some(message), Look::Primary, palette)
}

fn disconnect_text(name: &str, tunnels: usize, terminals: usize, transfers: usize, approvals: usize) -> String {
    let name = fit(&printable(name), NAME_CELLS);
    let mut lines = vec![porthmos_core::i18n::text_with("gui.disconnect.question", &[("name", &name)])];
    let stopped = [
        ("gui.disconnect.tunnels", tunnels),
        ("gui.disconnect.terminals", terminals),
        ("gui.disconnect.transfers", transfers),
        ("gui.disconnect.approvals", approvals),
    ];
    for (key, count) in stopped {
        if count > 0 {
            lines.push(porthmos_core::i18n::plural(key, count));
        }
    }
    lines.join("\n")
}

pub(super) fn body_text<'a>(content: String, palette: &Palette) -> Element<'a, Message> {
    text(content).size(porthmos_ui::text::BODY).font(SANS).color(palette.fg).into()
}

fn mono_box<'a>(content: String, palette: &Palette) -> Element<'a, Message> {
    let face = porthmos_ui::card::face(palette);
    let shown = text(content)
        .size(porthmos_ui::text::BODY)
        .font(porthmos_ui::code_mono())
        .color(palette.fg_bright)
        .wrapping(text::Wrapping::Glyph);
    container(shown).padding(SM).width(Length::Fill).style(move |_| face).into()
}

fn production_banner<'a>(server: &str, palette: &Palette) -> Element<'a, Message> {
    let color = palette.warn;
    let words = porthmos_core::i18n::text_with("gui.delete.production", &[("name", &fit(server, NAME_CELLS))]);
    container(wrapped_label(words, color))
        .padding(SM)
        .width(Length::Fill)
        .style(move |_| crate::view::environment::chip_face(color))
        .into()
}

fn name_input<'a>(value: &str, palette: &Palette) -> Element<'a, Message> {
    text_input(&tr("Name"), value)
        .style(crate::view::input::style(palette))
        .id(App::dialog_input_id())
        .on_input(Message::ModalTyped)
        .on_submit(Message::ModalAccepted)
        .size(porthmos_ui::text::BODY)
        .font(SANS)
        .into()
}

fn name_prompt<'a>(value: &str, error: &Option<String>, palette: &Palette) -> Element<'a, Message> {
    let mut content = column![name_input(value, palette)].spacing(SM);
    if let Some(error) = error {
        content = content.push(label(error.clone(), palette.err));
    }
    content.into()
}

const PERMISSION_CLASSES: [(&str, u32); 3] = [("User", 0o100), ("Group", 0o010), ("Other", 0o001)];
const PERMISSION_KINDS: [(&str, u32); 3] = [("Read", 4), ("Write", 2), ("Execute", 1)];
const PERMISSION_SPECIALS: [(&str, u32); 3] = [("Set user ID", 0o4000), ("Set group ID", 0o2000), ("Sticky", 0o1000)];
const PERMISSION_LABEL_WIDTH: f32 = 60.0;
const PERMISSION_CELL_WIDTH: f32 = 80.0;

fn permissions_title(entries: &[porthmos_core::Entry]) -> String {
    match entries {
        [only] => porthmos_core::i18n::text_with(
            "permissions.dialog_one",
            &[("name", &fit(&printable(&only.name), NAME_CELLS))],
        ),
        many => porthmos_core::i18n::text_with("permissions.dialog_many", &[("count", &many.len().to_string())]),
    }
}

fn permissions_body<'a>(mode: u32, recursive: bool, has_folder: bool, palette: &Palette) -> Element<'a, Message> {
    let grid = permissions_grid(mode, palette);
    if !has_folder {
        return grid;
    }
    let inside = checkbox(recursive)
        .label(tr("Apply to everything inside folders"))
        .text_size(13.0)
        .on_toggle(Message::PermissionsRecursiveToggled)
        .style(crate::view::checkbox::style(palette));
    column![grid, inside].spacing(MD).into()
}

fn permissions_grid<'a>(mode: u32, palette: &Palette) -> Element<'a, Message> {
    let cell = |content: Element<'a, Message>| container(content).width(Length::Fixed(PERMISSION_CELL_WIDTH));
    let mut header =
        row![label(String::new(), palette.fg_dim).width(Length::Fixed(PERMISSION_LABEL_WIDTH))].spacing(SM);
    for (kind, _) in PERMISSION_KINDS {
        header = header.push(cell(label(tr(kind), palette.fg_dim).into()));
    }
    let mut rows = column![header].spacing(MD);
    for (class, unit) in PERMISSION_CLASSES {
        let mut line = row![label(tr(class), palette.fg_dim).width(Length::Fixed(PERMISSION_LABEL_WIDTH))]
            .spacing(SM)
            .align_y(alignment::Vertical::Center);
        for (_, weight) in PERMISSION_KINDS {
            let bit = unit * weight;
            line = line.push(cell(
                checkbox(mode & bit != 0)
                    .on_toggle(move |on| Message::PermissionToggled(bit, on))
                    .style(crate::view::checkbox::style(palette))
                    .into(),
            ));
        }
        rows = rows.push(line);
    }
    let mut specials = column![].spacing(SM);
    for (name, bit) in PERMISSION_SPECIALS {
        specials = specials.push(
            checkbox(mode & bit != 0)
                .label(tr(name))
                .text_size(13.0)
                .on_toggle(move |on| Message::PermissionToggled(bit, on))
                .style(crate::view::checkbox::style(palette)),
        );
    }
    column![rows, specials, label(format!("{}   {}", mode_text(mode), symbolic(mode)), palette.fg_dim)]
        .spacing(MD)
        .into()
}

fn buttons<'a>(accept: &str, decline: &str, palette: &Palette) -> Element<'a, Message> {
    row![primary_button(accept, Message::ModalAccepted, palette), button(decline, Message::ModalDeclined, palette)]
        .spacing(SM)
        .into()
}

fn cautious_buttons<'a>(accept: &str, decline: &str, palette: &Palette) -> Element<'a, Message> {
    row![
        text_button(accept, Some(Message::ModalAccepted), Look::Danger, palette),
        primary_button(decline, Message::ModalDeclined, palette)
    ]
    .spacing(SM)
    .into()
}

fn conflict_explanation() -> String {
    porthmos_core::i18n::text("edit.conflict_explanation")
}

fn question_width(diff: &DiffPane) -> f32 {
    match diff {
        DiffPane::Ready(_) => DIFF_WIDTH,
        DiffPane::Idle | DiffPane::Comparing | DiffPane::Failed(_) => DIALOG_WIDTH,
    }
}

fn conflict_content<'a>(diff: &DiffPane, palette: &Palette) -> Element<'a, Message> {
    match diff {
        DiffPane::Ready(outcome) => edit_diff::body(outcome, palette),
        DiffPane::Failed(message) => column![
            wrapped_label(edit_diff::failed_text(message), palette.err),
            body_text(conflict_explanation(), palette),
        ]
        .spacing(SM)
        .into(),
        DiffPane::Idle | DiffPane::Comparing => body_text(conflict_explanation(), palette),
    }
}

fn conflict_buttons<'a>(diff: &DiffPane, palette: &Palette) -> Element<'a, Message> {
    let overwrite = button(&tr("Overwrite"), Message::EditAnswered(EditChoice::Upload), palette);
    let keep = primary_button(&tr("Keep mine as a copy"), Message::EditAnswered(EditChoice::KeepCopy), palette);
    let cancel = button(&tr("Cancel"), Message::EditAnswered(EditChoice::Cancel), palette);
    match diff {
        DiffPane::Ready(_) => {
            row![overwrite, keep, cancel, button(&tr("Back"), Message::EditDiffBack, palette)].spacing(SM).into()
        }
        DiffPane::Comparing => {
            row![text_button(&tr("Comparing\u{2026}"), None, Look::Normal, palette), overwrite, keep, cancel]
                .spacing(SM)
                .into()
        }
        DiffPane::Idle | DiffPane::Failed(_) => {
            row![button(&tr("Show differences"), Message::EditShowDiff, palette), overwrite, keep, cancel]
                .spacing(SM)
                .into()
        }
    }
}

pub fn vertical_place(modal: Option<&Modal>) -> alignment::Vertical {
    match modal {
        Some(Modal::Snippet { .. } | Modal::SnippetRun(_)) => alignment::Vertical::Top,
        _ => alignment::Vertical::Center,
    }
}

pub fn overlay(app: &App) -> Option<Element<'_, Message>> {
    let palette = app.palette();
    let (title, content, buttons) = match app.modal()? {
        Modal::Feature(inner) => {
            let content = app.features().modal(inner, palette)?;
            let buttons = if content.cautious {
                cautious_buttons(&content.accept, &content.cancel, palette)
            } else {
                buttons(&content.accept, &content.cancel, palette)
            };
            (content.title, content.body.map(Message::Feature), buttons)
        }
        Modal::Question(Dialog::Confirm { title, body, fingerprint, .. }) => (
            title.clone(),
            column![body_text(body.clone(), palette), mono_box(fingerprint.clone(), palette)].spacing(SM).into(),
            cautious_buttons(&tr("Trust and connect"), &tr("Cancel"), palette),
        ),
        Modal::Question(Dialog::Password { title, prompt, text: typed, save, .. }) => {
            let input = text_input("", typed.as_str())
                .style(crate::view::input::style(palette))
                .id(App::dialog_input_id())
                .secure(true)
                .on_input(|value| Message::DialogTyped(Typed::new(value)))
                .on_submit(Message::ModalAccepted)
                .size(porthmos_ui::text::BODY)
                .font(SANS);
            let mut content = column![body_text(prompt.clone(), palette), input].spacing(SM);
            if let Some(save) = save {
                content = content.push(
                    checkbox(*save)
                        .label(tr("Save in keyring"))
                        .text_size(13.0)
                        .on_toggle(Message::PasswordSaveToggled)
                        .style(crate::view::checkbox::style(palette)),
                );
            }
            if let Some(hint) = app.keyring_hint() {
                content = content.push(wrapped_label(hint, palette.fg_dim));
            }
            (title.clone(), content.into(), buttons(&tr("OK"), &tr("Cancel"), palette))
        }
        Modal::NewFolder { text, error, .. } => {
            (tr("New folder"), name_prompt(text, error, palette), buttons(&tr("Create"), &tr("Cancel"), palette))
        }
        Modal::BookmarkName { text, error, .. } => {
            (tr("Bookmark this folder"), name_prompt(text, error, palette), buttons(&tr("Add"), &tr("Cancel"), palette))
        }
        Modal::Info { title, body } => (
            title.clone(),
            body_text(body.clone(), palette),
            primary_button(&tr("Close"), Message::ModalAccepted, palette),
        ),
        Modal::ConfirmDisconnect { name, tunnels, terminals, transfers, approvals, .. } => (
            tr("Disconnect?"),
            body_text(disconnect_text(name, *tunnels, *terminals, *transfers, *approvals), palette),
            cautious_buttons(&tr("Disconnect"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmClearHistory => (
            tr("Clear history"),
            body_text(tr("Clear the whole transfer history?"), palette),
            cautious_buttons(&tr("Clear"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmPaste { text, production: Some((server, why)), .. } => (
            tr("Paste on a Production server?"),
            body_text(production_paste_question(server, *why, text), palette),
            cautious_buttons(&tr("Paste"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmPaste { text, .. } => (
            tr("Paste several lines?"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.terminal.paste_question",
                    &[
                        ("count", &crate::drawer::paste::paste_line_count(text).to_string()),
                        ("preview", &crate::drawer::paste::paste_preview(text)),
                    ],
                ),
                palette,
            ),
            buttons(&tr("Paste"), &tr("Cancel"), palette),
        ),
        Modal::OpenLink { target } => (
            tr("Open link?"),
            body_text(porthmos_core::i18n::text_with("gui.terminal.link_question", &[("target", target)]), palette),
            cautious_buttons(&tr("Open"), &tr("Cancel"), palette),
        ),
        Modal::Permissions { mode, entries, recursive, .. } => (
            permissions_title(entries),
            permissions_body(*mode, *recursive, entries.iter().any(|entry| entry.is_dir), palette),
            buttons(&tr("Apply"), &tr("Cancel"), palette),
        ),
        Modal::Properties { pane, .. } => {
            (pane.title.clone(), properties::body(pane, palette), properties::buttons(pane, palette))
        }
        Modal::Rename { text, error, .. } => {
            (tr("Rename"), name_prompt(text, error, palette), buttons(&tr("Rename"), &tr("Cancel"), palette))
        }
        Modal::Conflict { view, apply_to_rest } => (
            conflict::title(view).to_string(),
            conflict::body(view, *apply_to_rest, palette),
            conflict::buttons(view, palette),
        ),
        Modal::EditQuestion { name, kind, diff, .. } => {
            let title = edit_question_title(name, *kind);
            match kind {
                EditQuestionKind::Upload => (
                    title,
                    body_text(tr("The file was changed. Upload it back to the server?"), palette),
                    row![
                        primary_button(&tr("Upload"), Message::EditAnswered(EditChoice::Upload), palette),
                        button(&tr("Discard"), Message::EditAnswered(EditChoice::Cancel), palette),
                    ]
                    .spacing(SM)
                    .into(),
                ),
                EditQuestionKind::Conflict => (title, conflict_content(diff, palette), conflict_buttons(diff, palette)),
            }
        }
        Modal::EditWaiting { name, .. } => (
            tr("Editing"),
            body_text(waiting_notice(name), palette),
            primary_button(&tr("Done"), Message::EditDoneEditing, palette),
        ),
        Modal::ConfirmQuit { transfers, edits } => (
            tr("Quit Porthmos"),
            body_text(quit_text(*transfers, *edits), palette),
            cautious_buttons(&tr("Quit"), &tr("Cancel"), palette),
        ),
        Modal::SyncOptions {
            name,
            offer_both,
            direction,
            by,
            subfolders,
            mirror,
            error,
            local_dir,
            remote_dir,
            ..
        } => (
            porthmos_core::i18n::text_with("sync.form_title", &[("name", &fit(&printable(name), NAME_CELLS))]),
            sync_options::with_folders(
                local_dir,
                remote_dir,
                sync_options::body(*direction, *by, *subfolders, *mirror, *offer_both, error, palette),
                palette,
            ),
            buttons(&tr("Start"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmSyncDelete { message, .. } => {
            (tr("Delete"), body_text(message.clone(), palette), cautious_buttons(&tr("Delete"), &tr("Cancel"), palette))
        }
        Modal::Tunnel { draft, connections, errors } => (
            tunnel_form::title(draft),
            tunnel_form::body(draft, connections, errors, palette),
            buttons(&tunnel_form::accept_title(draft), &tr("Cancel"), palette),
        ),
        Modal::Snippet { draft, problem } => (
            snippet_form::title(draft),
            snippet_form::body(draft, *problem, palette),
            buttons(&snippet_form::accept_title(draft), &tr("Cancel"), palette),
        ),
        Modal::SnippetRun(dialog) => {
            (snippet_run::title(dialog), snippet_run::body(dialog, palette), snippet_run::buttons(dialog, palette))
        }
        Modal::KeyGenerate { draft, problem } => (
            key_generate::title(),
            key_generate::body(draft, problem.as_ref(), palette),
            buttons(&key_generate::accept_title(), &tr("Cancel"), palette),
        ),
        Modal::KeyInstall(dialog) => (
            key_install::title(dialog),
            key_install::body(dialog, palette),
            buttons(&key_install::accept_title(), &tr("Cancel"), palette),
        ),
        Modal::KeyImport { draft, problem } => (
            key_import::title(),
            key_import::body(draft, problem.as_ref(), palette),
            buttons(&key_import::accept_title(), &tr("Cancel"), palette),
        ),
        Modal::KeyUse(dialog) => (
            key_use::title(dialog),
            key_use::body(dialog, palette),
            buttons(&key_use::accept_title(), &tr("Cancel"), palette),
        ),
        Modal::ConfirmRemoveKey { connection, label, .. } => (
            tr("Remove key"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.keys.remove_question",
                    &[
                        ("label", &fit(&printable(label), NAME_CELLS)),
                        ("name", &fit(&printable(connection), NAME_CELLS)),
                    ],
                ),
                palette,
            ),
            cautious_buttons(&tr("Remove"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmRemovePolicy { name, used_by } => (
            tr("Remove policy"),
            body_text(policy_removal_text(name, *used_by), palette),
            cautious_buttons(&tr("Remove"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmDeleteConversation { title, .. } => (
            tr("Delete conversation"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.agent.delete_question",
                    &[("title", &crate::view::text_fit::fit(title, 60))],
                ),
                palette,
            ),
            cautious_buttons(&tr("Delete"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmDeleteSnippet { name } => (
            tr("Delete snippet"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.snippets.delete_question",
                    &[("name", &fit(&printable(name), NAME_CELLS))],
                ),
                palette,
            ),
            cautious_buttons(&tr("Delete"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmRestartTunnel { key } => (
            tr("Restart tunnel?"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.tunnels.restart_question",
                    &[("name", &fit(&printable(&key.name), NAME_CELLS))],
                ),
                palette,
            ),
            buttons(&tr("Restart now"), &tr("Later"), palette),
        ),
        Modal::ConfirmDeleteTunnel { key } => (
            tr("Delete tunnel"),
            body_text(
                porthmos_core::i18n::text_with(
                    "gui.tunnels.delete_question",
                    &[("name", &fit(&printable(&key.name), NAME_CELLS))],
                ),
                palette,
            ),
            cautious_buttons(&tr("Delete"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmSignal { name, pid, signal, .. } => (
            health::signal_title(*signal),
            body_text(health::signal_question(*signal, name, *pid), palette),
            cautious_buttons(&health::signal_accept(*signal), &tr("Cancel"), palette),
        ),
        Modal::ConfirmServiceAction { unit, verb, privilege, .. } => (
            services::title(*verb),
            services::body(unit, *verb, *privilege, palette),
            cautious_buttons(&services::accept(*verb), &tr("Cancel"), palette),
        ),
        Modal::ConfirmDockerPrune { kind, privilege, .. } => (
            crate::view::docker::prune_title(*kind),
            crate::view::docker::prune_body(*kind, *privilege, palette),
            cautious_buttons(&tr("Remove"), &tr("Cancel"), palette),
        ),
        Modal::DockerInput { kind, text, error, .. } => {
            let (title, accept) = match kind {
                porthmos_core::ResourceKind::Images => (tr("Pull an image"), tr("Pull")),
                _ => (tr("Bring up a project"), tr("Bring up")),
            };
            let prompt = label(crate::docker_view::prompt(*kind), palette.fg_muted);
            let body = column![prompt, name_prompt(text, error, palette)].spacing(crate::view::spacing::SM);
            (title, body.into(), buttons(&accept, &tr("Cancel"), palette))
        }
        Modal::ConfirmDockerAction { kind, name, verb, privilege, .. } => (
            crate::docker_view::verb_text(*verb),
            super::docker::question_body(*kind, *verb, name, *privilege, palette),
            cautious_buttons(&crate::docker_view::verb_text(*verb), &tr("Cancel"), palette),
        ),
        Modal::ConfirmContainerAction { name, verb, privilege, .. } => (
            containers::title(*verb),
            containers::question_body(name, *verb, *privilege, palette),
            cautious_buttons(&containers::accept(*verb), &tr("Cancel"), palette),
        ),
        Modal::Renice { name, pid, text, error, .. } => (
            tr("Change priority"),
            health::renice_body(name, *pid, text, error, palette),
            buttons(&tr("Change"), &tr("Cancel"), palette),
        ),
        Modal::ConfirmDelete { side, entries, place, count } => {
            let lines = delete_lines(entries, place, count.as_ref()).join("\n");
            let mut content = column![body_text(lines, palette)].spacing(SM);
            if let Some(server) = app.production_server(*side) {
                content = content.push(production_banner(&server, palette));
            }
            (tr("Delete"), content.into(), cautious_buttons(&tr("Delete"), &tr("Cancel"), palette))
        }
    };
    let width = match app.modal() {
        Some(Modal::Conflict { .. }) => CONFLICT_WIDTH,
        Some(Modal::EditQuestion { diff, .. }) => question_width(diff),
        Some(Modal::Properties { .. }) => properties::WIDTH,
        Some(Modal::Feature(inner)) => {
            app.features().modal(inner, palette).map_or(DIALOG_WIDTH, |content| content.width)
        }
        Some(Modal::Tunnel { .. }) => TUNNEL_WIDTH,
        Some(Modal::Snippet { .. } | Modal::SnippetRun(_) | Modal::KeyGenerate { .. } | Modal::KeyImport { .. }) => {
            SNIPPET_WIDTH
        }
        _ => DIALOG_WIDTH,
    };
    let frame = floating(Level::Modal, radius::FLOATING, palette);
    let body = column![bold_label(title, palette.fg_bright), content, buttons].spacing(MD);
    let boxed = container(body).padding(LG).width(Length::Fill).max_width(width).style(move |_| frame);
    let backdrop = crate::view::scrim(palette);
    let placed = container(boxed)
        .padding(LG)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Center)
        .align_y(vertical_place(app.modal()));
    Some(stack![backdrop, placed].into())
}

pub fn production_paste_question(server: &str, why: Caution, text: &str) -> String {
    let why = porthmos_core::i18n::text(match why {
        Caution::Removes => "gui.terminal.paste_why.removes",
        Caution::Disk => "gui.terminal.paste_why.disk",
        Caution::Power => "gui.terminal.paste_why.power",
        Caution::Lockout => "gui.terminal.paste_why.lockout",
        Caution::Wide => "gui.terminal.paste_why.wide",
        Caution::Unreadable => "gui.terminal.paste_why.unreadable",
        Caution::Overwrites => "gui.terminal.paste_why.overwrites",
        Caution::Sends => "gui.terminal.paste_why.sends",
        Caution::Opens => "gui.terminal.paste_why.opens",
    });
    let preview = crate::drawer::paste::paste_preview(text);
    porthmos_core::i18n::text_with(
        "gui.terminal.production_paste",
        &[("server", server), ("why", &why), ("preview", &preview)],
    )
}

pub fn policy_removal_text(name: &str, used_by: usize) -> String {
    let name = crate::view::text_fit::fit(name, 60);
    let values = [("name", name.as_str())];
    match used_by {
        0 => porthmos_core::i18n::text_with("gui.agent.policy.remove_unused", &values),
        _ => porthmos_core::i18n::plural_with("gui.agent.policy.remove_used", used_by, &values),
    }
}

#[cfg(test)]
mod tests;

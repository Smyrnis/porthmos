//! The desktop half of the tunnels feature: the list page, the form, the dialogs and what the shell reads from it.

use std::time::{Duration, Instant};

use iced::widget::text;
use iced::{Element, Task};
use porthmos_core::i18n::label as tr;
use porthmos_core::{Command, Envelope, Severity, Summary};
use porthmos_feature_tunnels::{ID as TUNNELS_ID, TunnelCommand, TunnelEvent, TunnelKey};
use porthmos_ui::SANS;

use self::dialog::{accept_title, body as form_body, title as form_title};
use self::form::{DraftChange, DraftError, Field, TunnelDraft};
use self::list::stoppable;
use self::state::TunnelsState;
use super::{Enter, FeatureAction, FeatureId, FeatureView, ModalContent, Page, RailEntry, RailGroup, Shell};
use crate::theme::Palette;
use crate::view::text_fit::fit;

pub mod dialog;
pub mod form;
pub mod list;
pub mod state;

const FIRST_STATS_INTERVAL: Duration = Duration::from_secs(1);
const FORM_WIDTH: f32 = 560.0;
const DIALOG_WIDTH: f32 = 440.0;
const NAME_CELLS: usize = 60;
const SHOW: &str = "show_tunnels";
const NEW: &str = "new_tunnel";

#[derive(Debug, Clone)]
pub enum Message {
    Start(TunnelKey),
    Stop(TunnelKey),
    Restart(TunnelKey),
    DeleteRequested(TunnelKey),
    FormRequested(Option<TunnelKey>),
    Draft(DraftChange),
    /// Enter in a field of the form: the same as pressing its accept button.
    Submit,
    /// Another part of the shell asks for a new tunnel to a port of a connection.
    OpenForm {
        connection: String,
        remote_port: u16,
    },
}

/// The dialogs. The text being edited lives in the feature, so the form is only a marker.
#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    Form,
    ConfirmRestart { key: TunnelKey },
    ConfirmDelete { key: TunnelKey },
}

pub(crate) struct Form {
    pub(crate) draft: Box<TunnelDraft>,
    pub(crate) connections: Vec<String>,
    pub(crate) errors: Vec<(Field, DraftError)>,
}

#[derive(Default)]
pub struct Tunnels {
    pub(crate) state: TunnelsState,
    last_stats: Option<Instant>,
    pub(crate) form: Option<Form>,
}

fn command(shell: &mut Shell<'_, Modal>, command: TunnelCommand) {
    shell.send(Command::Feature(Envelope::new(TUNNELS_ID, command)));
}

impl Tunnels {
    fn read_jumps(&mut self, shell: &Shell<'_, Modal>) {
        let home = porthmos_core::Environment::from_process().home;
        let hosts = porthmos_ssh::ssh_config::load(home.as_deref()).unwrap_or_default();
        let jumps = self.state.rows.iter().filter_map(|row| {
            let entry = shell.entries.iter().find(|entry| entry.name == row.spec.connection)?;
            let declared = entry.options.get("proxy_jump").map(String::as_str);
            let hops = porthmos_ssh::jump_hops(&entry.name, &entry.host, entry.port, declared, &hosts);
            (!hops.is_empty()).then(|| (entry.name.clone(), hops))
        });
        self.state.jumps = jumps.collect();
    }

    fn open_form(&mut self, shell: &mut Shell<'_, Modal>, original: Option<TunnelKey>) {
        let (draft, connections) = match original {
            Some(key) => {
                let Some(row) = self.state.rows.iter().find(|row| row.spec.key() == key) else {
                    return;
                };
                (TunnelDraft::from_spec(&row.spec), vec![row.spec.connection.clone()])
            }
            None => {
                let Some(first) = shell.active.clone().or_else(|| shell.open.first().cloned()) else {
                    return shell.notice(Severity::Warning, tr("Connect to a server first"));
                };
                (TunnelDraft::new(&first), shell.open.clone())
            }
        };
        self.read_jumps(shell);
        shell.show(TUNNELS_ID);
        self.form = Some(Form { draft: Box::new(draft), connections, errors: Vec::new() });
        shell.modal(Modal::Form);
    }

    fn draft_changed(&mut self, change: DraftChange) {
        let Some(Form { draft, errors, .. }) = self.form.as_mut() else {
            return;
        };
        let cleared: &[Field] = match &change {
            DraftChange::Connection(_) => &[Field::Connection],
            DraftChange::Name(_) => &[Field::Name],
            DraftChange::Kind(_) => &[Field::TargetHost, Field::TargetPort],
            DraftChange::ListenHost(_) | DraftChange::AllowExternal(_) => &[Field::ListenHost],
            DraftChange::ListenPort(_) => &[Field::ListenPort],
            DraftChange::TargetHost(_) => &[Field::TargetHost],
            DraftChange::TargetPort(_) => &[Field::TargetPort],
            DraftChange::AutoStart(_) => &[],
        };
        errors.retain(|(field, _)| !cleared.contains(field));
        draft.apply(change);
    }

    fn save_draft(&mut self, shell: &mut Shell<'_, Modal>) {
        let Some(Form { draft, .. }) = self.form.take() else {
            return;
        };
        let Ok(spec) = draft.build() else {
            return;
        };
        let was_running = draft.original.as_ref().is_some_and(|original| {
            self.state.rows.iter().any(|row| row.spec.key() == *original && stoppable(&row.status))
        });
        let key = spec.key();
        command(shell, TunnelCommand::Save { original: draft.original.clone(), spec: Box::new(spec) });
        if was_running {
            shell.modal(Modal::ConfirmRestart { key });
        }
    }

    /// The tunnels a form for a port of a connection starts from: the port is forwarded to the same port here.
    fn open_for_port(&mut self, shell: &mut Shell<'_, Modal>, connection: String, port: u16) {
        self.open_form(shell, None);
        if let Some(Form { draft, .. }) = self.form.as_mut() {
            draft.name = format!("{connection}-{port}");
            draft.connection = connection;
            draft.target_host = "127.0.0.1".to_string();
            draft.target_port = port.to_string();
            draft.listen_port = port.to_string();
        }
    }
}

fn question<'a>(key: &TunnelKey, id: &str, palette: &Palette) -> Element<'a, Message> {
    let name = fit(&porthmos_core::edit::printable(&key.name), NAME_CELLS);
    let words = porthmos_core::i18n::text_with(id, &[("name", &name)]);
    text(words).size(porthmos_ui::text::BODY).font(SANS).color(palette.fg).into()
}

impl FeatureView for Tunnels {
    type Message = Message;
    type Modal = Modal;

    const ID: FeatureId = TUNNELS_ID;

    fn event(&mut self, shell: &mut Shell<'_, Modal>, event: &Envelope) -> Task<Message> {
        match event.payload::<TunnelEvent>() {
            Some(TunnelEvent::List(rows)) => {
                self.state.apply_list(rows.clone());
                self.read_jumps(shell);
            }
            Some(TunnelEvent::Status { key, status }) => self.state.apply_status(key, status.clone()),
            Some(TunnelEvent::Stats(batch)) => {
                let now = Instant::now();
                let elapsed = self.last_stats.map_or(FIRST_STATS_INTERVAL, |before| now.duration_since(before));
                self.last_stats = Some(now);
                self.state.apply_stats(batch, elapsed);
            }
            None => {}
        }
        Task::none()
    }

    fn update(&mut self, shell: &mut Shell<'_, Modal>, message: Message) -> Task<Message> {
        match message {
            Message::Start(key) => command(shell, TunnelCommand::Start { key }),
            Message::Stop(key) => command(shell, TunnelCommand::Stop { key }),
            Message::Restart(key) => command(shell, TunnelCommand::Restart { key }),
            Message::DeleteRequested(key) => shell.modal(Modal::ConfirmDelete { key }),
            Message::FormRequested(original) => self.open_form(shell, original),
            Message::Draft(change) => self.draft_changed(change),
            Message::Submit => shell.accept_modal(),
            Message::OpenForm { connection, remote_port } => self.open_for_port(shell, connection, remote_port),
        }
        Task::none()
    }

    fn summary(&self) -> Summary {
        porthmos_feature_tunnels::summarize(&self.state.rows)
    }

    fn rail_entry(&self) -> Option<RailEntry> {
        Some(RailEntry { group: RailGroup::Connections, priority: 10, title: self.state.tab_label(), action: SHOW })
    }

    fn page<'a>(&'a self, palette: &'a Palette, width: f32) -> Option<Page<'a, Message>> {
        Some(Page {
            title: porthmos_core::i18n::text("gui.rail.tunnels"),
            summary: list::summary(&self.state),
            controls: list::controls(palette),
            body: list::view(&self.state, width, palette),
        })
    }

    fn actions() -> &'static [FeatureAction] {
        &[
            FeatureAction { name: SHOW, title: || tr("Show tunnels") },
            FeatureAction { name: NEW, title: || tr("New tunnel\u{2026}") },
        ]
    }

    fn run_action(&mut self, shell: &mut Shell<'_, Modal>, name: &'static str) -> Task<Message> {
        match name {
            SHOW => {
                self.read_jumps(shell);
                shell.show(TUNNELS_ID);
            }
            NEW => self.open_form(shell, None),
            _ => {}
        }
        Task::none()
    }

    fn modal<'a>(&'a self, modal: &'a Modal, palette: &'a Palette) -> Option<ModalContent<'a, Message>> {
        Some(match modal {
            Modal::Form => {
                let Form { draft, connections, errors } = self.form.as_ref()?;
                ModalContent {
                    title: form_title(draft),
                    body: form_body(draft, connections, errors, palette),
                    accept: accept_title(draft),
                    cancel: tr("Cancel"),
                    cautious: false,
                    width: FORM_WIDTH,
                }
            }
            Modal::ConfirmRestart { key } => ModalContent {
                title: tr("Restart tunnel?"),
                body: question(key, "gui.tunnels.restart_question", palette),
                accept: tr("Restart now"),
                cancel: tr("Later"),
                cautious: false,
                width: DIALOG_WIDTH,
            },
            Modal::ConfirmDelete { key } => ModalContent {
                title: tr("Delete tunnel"),
                body: question(key, "gui.tunnels.delete_question", palette),
                accept: tr("Delete"),
                cancel: tr("Cancel"),
                cautious: true,
                width: DIALOG_WIDTH,
            },
        })
    }

    fn modal_accepted(&mut self, shell: &mut Shell<'_, Modal>, modal: Modal) -> Task<Message> {
        match modal {
            Modal::Form => self.save_draft(shell),
            Modal::ConfirmRestart { key } => command(shell, TunnelCommand::Restart { key }),
            Modal::ConfirmDelete { key } => command(shell, TunnelCommand::Delete { key }),
        }
        Task::none()
    }

    fn modal_refuses(&mut self, modal: &mut Modal) -> bool {
        let (Modal::Form, Some(Form { draft, errors, .. })) = (&*modal, self.form.as_mut()) else {
            return false;
        };
        match draft.build() {
            Ok(_) => false,
            Err(found) => {
                *errors = found;
                true
            }
        }
    }

    fn modal_enter(&self, modal: &Modal) -> Enter {
        match modal {
            Modal::Form => Enter::Ignored,
            Modal::ConfirmRestart { .. } => Enter::Accepts,
            Modal::ConfirmDelete { .. } => Enter::Declines,
        }
    }
}

#[cfg(test)]
mod tests;

use std::time::Duration;

use iced::keyboard::{Key, Modifiers};
use porthmos_core::{Command, Entry, Envelope, Event, Handover, Location, Severity, VfsPath};
use porthmos_feature_tunnels::{
    Endpoint, ID, Listen, TunnelCommand, TunnelEvent, TunnelInfo, TunnelKey, TunnelKind, TunnelSpec, TunnelStats,
    TunnelStatus,
};
use tokio::io::AsyncReadExt;

use super::form::{DraftChange, DraftKind, Field};
use super::{FeatureView, Form, Message as TunnelMessage, Modal as TunnelModal, Tunnels};
use crate::app::Message;
use crate::drawer::{DrawerView, TerminalSource};
use crate::features::{FeatureMessage, FeatureModal, RailGroup, TUNNELS};
use crate::modal::Modal;
use crate::shortcuts::{Action, KeyPress};
use crate::testing::{Harness, ShellEnd, shell_pipe};
use crate::tools::Tool;
use crate::workspace::Workspace;

const SHOW: Action = Action::Feature(TUNNELS, "show_tunnels");
const NEW: Action = Action::Feature(TUNNELS, "new_tunnel");
const PAGE: Workspace = Workspace::Feature(TUNNELS, RailGroup::Connections);

fn say(message: TunnelMessage) -> Message {
    Message::Feature(FeatureMessage::Tunnels(message))
}

fn tunnels(harness: &Harness) -> &Tunnels {
    &harness.app.features().tunnels
}

fn tab_label(harness: &Harness) -> String {
    tunnels(harness).rail_entry().expect("a rail entry").title
}

/// The command a tunnels message became on its way to the engine, if it is one.
fn tunnel_command(command: &Command) -> Option<&TunnelCommand> {
    match command {
        Command::Feature(envelope) => envelope.payload::<TunnelCommand>(),
        _ => None,
    }
}

fn form_open(harness: &Harness) -> bool {
    matches!(harness.app.modal(), Some(Modal::Feature(FeatureModal::Tunnels(TunnelModal::Form))))
}

fn form(harness: &Harness) -> &super::Form {
    assert!(form_open(harness), "the form should be open");
    tunnels(harness).form.as_ref().expect("a form")
}

fn confirm_restart(harness: &Harness) -> Option<&TunnelKey> {
    match harness.app.modal() {
        Some(Modal::Feature(FeatureModal::Tunnels(TunnelModal::ConfirmRestart { key }))) => Some(key),
        _ => None,
    }
}

fn info(connection: &str, name: &str, status: TunnelStatus) -> TunnelInfo {
    TunnelInfo {
        spec: TunnelSpec {
            connection: connection.to_string(),
            name: name.to_string(),
            kind: TunnelKind::Local {
                listen: "127.0.0.1:5432".parse::<Listen>().unwrap(),
                target: "db.internal:5432".parse::<Endpoint>().unwrap(),
            },
            allow_external: false,
            auto_start: false,
        },
        status,
        stats: TunnelStats::default(),
    }
}

fn running() -> TunnelStatus {
    TunnelStatus::Running { local: "127.0.0.1:5432".parse().unwrap() }
}

fn key(connection: &str, name: &str) -> TunnelKey {
    TunnelKey { connection: connection.to_string(), name: name.to_string() }
}

fn feed_tunnels(harness: &mut Harness, rows: Vec<TunnelInfo>) {
    harness.feed(Event::Feature(Envelope::new(ID, TunnelEvent::List(rows))));
}

fn connect(harness: &mut Harness, session: u64, name: &str, folder: &str) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: false });
    harness.feed(Event::Listed {
        location: Location::Session(session),
        path: VfsPath::new(folder),
        entries: Vec::<Entry>::new(),
    });
}

async fn opened_remote(harness: &mut Harness) -> ShellEnd {
    connect(harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let id = harness
        .sent()
        .into_iter()
        .find_map(|command| match command {
            Command::OpenTerminal { id, .. } => Some(id),
            _ => None,
        })
        .expect("an OpenTerminal command");
    let (stream, mut end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: Handover::new(stream) });
    let cd = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/data"));
    let mut bytes = vec![0u8; cd.len()];
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_exact(&mut bytes)).await.unwrap().unwrap();
    end
}

fn type_key(harness: &mut Harness, character: &str) {
    let key = Key::Character(character.into());
    harness.press(Message::KeyPressed(KeyPress {
        key: key.clone(),
        modified_key: key,
        modifiers: Modifiers::empty(),
        text: Some(character.into()),
    }));
}

async fn expect_silence(end: &mut ShellEnd) {
    let mut buffer = [0u8; 1];
    let waited = tokio::time::timeout(Duration::from_millis(150), end.from_client.read(&mut buffer)).await;
    assert!(waited.is_err(), "nothing should have been written, got {buffer:?}");
}

#[tokio::test]
async fn the_tunnels_entry_follows_transfers_and_shows_the_running_count() {
    let mut harness = Harness::new();
    assert_eq!(tab_label(&harness), "Tunnels");

    feed_tunnels(&mut harness, vec![info("a", "one", running()), info("a", "two", TunnelStatus::Stopped)]);

    assert_eq!(tab_label(&harness), "Tunnels · 1");
    assert_eq!(&crate::view::drawer::strip_labels(&harness.app)[..2], ["Transfers", "History"]);
}

#[tokio::test]
async fn showing_the_tunnels_page_and_keys_no_longer_reach_a_shell() {
    let mut harness = Harness::new();
    let mut end = opened_remote(&mut harness).await;

    harness.press(Message::ActionRequested(SHOW));
    type_key(&mut harness, "x");

    assert_eq!(harness.app.workspace(), PAGE);
    assert!(!harness.app.terminal_has_keys());
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn selecting_a_terminal_tab_returns_to_terminals() {
    let mut harness = Harness::new();
    let mut end = opened_remote(&mut harness).await;
    harness.press(Message::HistoryViewSelected);
    let tab = harness.app.drawer().active_tab().unwrap().id;

    harness.press(Message::TerminalTabSelected(tab));
    type_key(&mut harness, "x");

    assert_eq!(harness.app.drawer().view, DrawerView::Terminals);
    let mut byte = [0u8; 1];
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_exact(&mut byte)).await.unwrap().unwrap();
    assert_eq!(&byte, b"x");
}

#[tokio::test]
async fn the_show_tunnels_action_opens_the_page_even_without_a_terminal() {
    let mut harness = Harness::new();

    harness.press(Message::ActionRequested(SHOW));

    assert_eq!(harness.app.workspace(), PAGE);
    assert!(!harness.app.drawer().open);
}

#[tokio::test]
async fn start_stop_restart_and_delete_buttons_send_the_matching_commands() {
    let mut harness = Harness::new();
    let one = key("a", "one");
    harness.sent();

    harness.press(say(TunnelMessage::Start(one.clone())));
    harness.press(say(TunnelMessage::Stop(one.clone())));
    harness.press(say(TunnelMessage::Restart(one.clone())));
    harness.press(say(TunnelMessage::DeleteRequested(one.clone())));
    harness.press(Message::ModalAccepted);

    let sent = harness.sent();
    assert!(matches!(tunnel_command(&sent[0]), Some(TunnelCommand::Start { key }) if *key == one), "{sent:?}");
    assert!(matches!(tunnel_command(&sent[1]), Some(TunnelCommand::Stop { key }) if *key == one), "{sent:?}");
    assert!(matches!(tunnel_command(&sent[2]), Some(TunnelCommand::Restart { key }) if *key == one), "{sent:?}");
    assert!(matches!(tunnel_command(&sent[3]), Some(TunnelCommand::Delete { key }) if *key == one), "{sent:?}");
}

#[tokio::test]
async fn an_offline_tunnels_start_is_disabled() {
    assert!(!super::list::start_enabled(&TunnelStatus::Offline));
    assert!(!super::list::start_enabled(&TunnelStatus::Starting));
    assert!(!super::list::start_enabled(&running()));
    assert!(super::list::start_enabled(&TunnelStatus::Stopped));
    assert!(super::list::start_enabled(&TunnelStatus::Lost));
}

#[tokio::test]
async fn status_and_stats_events_update_the_rows() {
    let mut harness = Harness::new();
    feed_tunnels(&mut harness, vec![info("a", "one", TunnelStatus::Stopped)]);

    harness.feed(Event::Feature(Envelope::new(ID, TunnelEvent::Status { key: key("a", "one"), status: running() })));
    harness.feed(Event::Feature(Envelope::new(
        ID,
        TunnelEvent::Stats(vec![(
            key("a", "one"),
            TunnelStats { bytes_up: 7, bytes_down: 9, errors: 2, ..TunnelStats::default() },
        )]),
    )));

    let row = &tunnels(&harness).state.rows[0];
    assert_eq!(row.status, running());
    assert_eq!((row.stats.bytes_up, row.stats.bytes_down, row.stats.errors), (7, 9, 2));
}

#[tokio::test]
async fn terminal_chords_are_ignored_in_the_tunnels_view() {
    let mut harness = Harness::new();
    let _end = opened_remote(&mut harness).await;
    harness.press(Message::ActionRequested(SHOW));
    harness.sent();
    let panes = harness.app.drawer().panes.len();

    let key = Key::Character("d".into());
    harness.press(Message::KeyPressed(KeyPress {
        key: key.clone(),
        modified_key: key,
        modifiers: Modifiers::CTRL | Modifiers::SHIFT,
        text: None,
    }));

    assert!(harness.sent().is_empty());
    assert_eq!(harness.app.drawer().panes.len(), panes);
    assert_eq!(harness.app.workspace(), PAGE);
}

#[tokio::test]
async fn the_tunnels_page_builds_with_rows_of_every_status() {
    let mut harness = Harness::new();
    feed_tunnels(
        &mut harness,
        vec![
            info("a", "stopped", TunnelStatus::Stopped),
            info("a", "offline", TunnelStatus::Offline),
            info("a", "starting", TunnelStatus::Starting),
            info("a", "running", running()),
            info("a", "failed", TunnelStatus::Failed(porthmos_core::Message::new("port in use"))),
            info("a", "lost", TunnelStatus::Lost),
        ],
    );
    harness.press(Message::ActionRequested(SHOW));

    let _ = crate::view::root(&harness.app);
}

#[tokio::test]
async fn an_empty_tunnels_view_still_builds() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(SHOW));

    let _ = crate::view::root(&harness.app);
    assert!(!matches!(harness.app.tool(), Some(Tool::Palette(_))));
}

fn fill(harness: &mut Harness, name: &str) {
    for change in [
        DraftChange::Name(name.to_string()),
        DraftChange::ListenPort("5432".to_string()),
        DraftChange::TargetHost("db.internal".to_string()),
        DraftChange::TargetPort("5432".to_string()),
    ] {
        harness.press(say(TunnelMessage::Draft(change)));
    }
}

fn saves(sent: &[Command]) -> Vec<(Option<TunnelKey>, String)> {
    sent.iter()
        .filter_map(|command| match tunnel_command(command) {
            Some(TunnelCommand::Save { original, spec }) => Some((original.clone(), spec.name.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn new_tunnel_opens_the_form_for_a_connected_connection_and_submit_saves_it() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv");
    harness.sent();

    harness.press(Message::ActionRequested(NEW));

    let Form { draft, connections, .. } = form(&harness);
    assert_eq!(draft.connection, "alpha");
    assert_eq!(connections, &vec!["alpha".to_string()]);
    assert_eq!(harness.app.workspace(), PAGE);

    fill(&mut harness, "postgres");
    harness.press(Message::ModalAccepted);

    assert!(harness.app.modal().is_none());
    assert_eq!(saves(&harness.sent()), vec![(None, "postgres".to_string())]);
}

#[tokio::test]
async fn submitting_an_invalid_draft_keeps_the_form_open_and_sends_nothing() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv");
    harness.press(Message::ActionRequested(NEW));
    harness.sent();
    harness.press(say(TunnelMessage::Draft(DraftChange::ListenPort("80a".to_string()))));

    harness.press(Message::ModalAccepted);

    let Form { errors, .. } = form(&harness);
    assert!(errors.iter().any(|(field, _)| *field == Field::ListenPort), "{errors:?}");
    assert!(errors.iter().any(|(field, _)| *field == Field::Name), "{errors:?}");
    assert!(harness.sent().is_empty());
}

#[tokio::test]
async fn typing_clears_the_error_of_the_field_being_edited() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv");
    harness.press(Message::ActionRequested(NEW));
    harness.press(Message::ModalAccepted);

    harness.press(say(TunnelMessage::Draft(DraftChange::Name("x".to_string()))));

    let Form { errors, .. } = form(&harness);
    assert!(!errors.iter().any(|(field, _)| *field == Field::Name), "{errors:?}");
    assert!(errors.iter().any(|(field, _)| *field == Field::ListenPort), "{errors:?}");
}

#[tokio::test]
async fn new_tunnel_without_a_connected_connection_says_so() {
    let mut harness = Harness::new();

    harness.press(Message::ActionRequested(NEW));

    assert!(harness.app.modal().is_none());
    let notice = harness.app.notices().last().expect("a notice");
    assert_eq!(notice.severity, Severity::Warning);
}

#[tokio::test]
async fn editing_a_stopped_tunnel_saves_without_asking() {
    let mut harness = Harness::new();
    feed_tunnels(&mut harness, vec![info("alpha", "one", TunnelStatus::Stopped)]);
    harness.sent();

    harness.press(say(TunnelMessage::FormRequested(Some(key("alpha", "one")))));
    harness.press(say(TunnelMessage::Draft(DraftChange::Name("renamed".to_string()))));
    harness.press(Message::ModalAccepted);

    assert!(harness.app.modal().is_none());
    let sent = harness.sent();
    assert_eq!(saves(&sent), vec![(Some(key("alpha", "one")), "renamed".to_string())]);
    assert!(!sent.iter().any(|command| matches!(tunnel_command(command), Some(TunnelCommand::Restart { .. }))));
}

#[tokio::test]
async fn the_connection_of_an_edited_tunnel_is_fixed() {
    let mut harness = Harness::new();
    feed_tunnels(&mut harness, vec![info("alpha", "one", TunnelStatus::Stopped)]);

    harness.press(say(TunnelMessage::FormRequested(Some(key("alpha", "one")))));

    let Form { draft, connections, .. } = form(&harness);
    assert_eq!(draft.original, Some(key("alpha", "one")));
    assert_eq!(connections, &vec!["alpha".to_string()]);
}

#[tokio::test]
async fn editing_a_running_tunnel_asks_to_restart_and_restart_sends_save_then_restart() {
    let mut harness = Harness::new();
    feed_tunnels(&mut harness, vec![info("alpha", "one", running())]);
    harness.sent();

    harness.press(say(TunnelMessage::FormRequested(Some(key("alpha", "one")))));
    harness.press(say(TunnelMessage::Draft(DraftChange::Name("renamed".to_string()))));
    harness.press(Message::ModalAccepted);

    assert_eq!(confirm_restart(&harness), Some(&key("alpha", "renamed")));
    let before = harness.sent();
    assert_eq!(saves(&before).len(), 1);
    assert!(!before.iter().any(|command| matches!(tunnel_command(command), Some(TunnelCommand::Restart { .. }))));

    harness.press(Message::ModalAccepted);

    let after = harness.sent();
    assert!(
        matches!(after.as_slice(), [command] if matches!(tunnel_command(command), Some(TunnelCommand::Restart { key: restarted }) if *restarted == key("alpha", "renamed"))),
        "{after:?}"
    );
}

#[tokio::test]
async fn declining_the_restart_saves_only() {
    let mut harness = Harness::new();
    feed_tunnels(&mut harness, vec![info("alpha", "one", running())]);
    harness.press(say(TunnelMessage::FormRequested(Some(key("alpha", "one")))));
    harness.press(Message::ModalAccepted);
    harness.sent();

    harness.press(Message::ModalDeclined);

    assert!(harness.app.modal().is_none());
    assert!(harness.sent().is_empty());
}

#[tokio::test]
async fn deleting_asks_first_and_only_the_confirmation_sends_the_command() {
    let mut harness = Harness::new();
    harness.sent();

    harness.press(say(TunnelMessage::DeleteRequested(key("alpha", "one"))));

    assert!(matches!(
        harness.app.modal(),
        Some(Modal::Feature(FeatureModal::Tunnels(TunnelModal::ConfirmDelete { .. })))
    ));
    assert!(harness.sent().is_empty());

    harness.press(Message::ModalDeclined);
    assert!(harness.sent().is_empty());

    harness.press(say(TunnelMessage::DeleteRequested(key("alpha", "one"))));
    harness.press(Message::ModalAccepted);
    assert!(matches!(
        harness.sent().as_slice(),
        [command] if matches!(tunnel_command(command), Some(TunnelCommand::Delete { key: deleted }) if *deleted == key("alpha", "one"))
    ));
}

#[tokio::test]
async fn enter_in_the_delete_prompt_does_not_delete() {
    let mut harness = Harness::new();
    harness.press(say(TunnelMessage::DeleteRequested(key("alpha", "one"))));
    harness.sent();

    let enter = Key::Named(iced::keyboard::key::Named::Enter);
    harness.press(Message::KeyPressed(KeyPress {
        key: enter.clone(),
        modified_key: enter,
        modifiers: Modifiers::empty(),
        text: None,
    }));

    assert!(harness.sent().is_empty());
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn a_draft_change_without_the_form_open_does_nothing() {
    let mut harness = Harness::new();

    harness.press(say(TunnelMessage::Draft(DraftChange::Kind(DraftKind::Dynamic))));

    assert!(harness.app.modal().is_none());
}

fn remote_info(name: &str, status: TunnelStatus) -> TunnelInfo {
    let mut row = info("a", name, status);
    row.spec.kind = TunnelKind::Remote {
        listen: Listen::parse_server_side("127.0.0.1:0").unwrap(),
        target: "127.0.0.1:3000".parse::<Endpoint>().unwrap(),
    };
    row
}

#[tokio::test]
async fn a_remote_tunnel_can_be_created_from_the_form_and_saved() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv");
    harness.sent();
    harness.press(Message::ActionRequested(NEW));

    for change in [
        DraftChange::Name("preview".to_string()),
        DraftChange::Kind(DraftKind::Remote),
        DraftChange::ListenPort("0".to_string()),
        DraftChange::TargetHost("127.0.0.1".to_string()),
        DraftChange::TargetPort("3000".to_string()),
    ] {
        harness.press(say(TunnelMessage::Draft(change)));
    }
    harness.press(Message::ModalAccepted);

    let sent = harness.sent();
    let Some(TunnelCommand::Save { spec, .. }) =
        sent.iter().find_map(|command| tunnel_command(command).filter(|c| matches!(c, TunnelCommand::Save { .. })))
    else {
        panic!("a save should have been sent");
    };
    assert!(matches!(&spec.kind, TunnelKind::Remote { listen, .. } if listen.port == 0));
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn the_drawer_builds_a_row_for_a_remote_tunnel() {
    let mut harness = Harness::new();
    feed_tunnels(
        &mut harness,
        vec![
            remote_info("stopped", TunnelStatus::Stopped),
            remote_info("running", TunnelStatus::Running { local: "127.0.0.1:41000".parse().unwrap() }),
        ],
    );
    harness.press(Message::ActionRequested(SHOW));

    let _ = crate::view::root(&harness.app);
}

fn close_first_tab(harness: &mut Harness) -> Vec<Command> {
    harness.sent();
    harness.press(Message::TabClosed(0));
    harness.sent()
}

fn disconnects(commands: &[Command]) -> usize {
    commands.iter().filter(|command| matches!(command, Command::Disconnect { session: 3 })).count()
}

fn asked(harness: &Harness) -> Option<(usize, usize, usize)> {
    match harness.app.modal() {
        Some(Modal::ConfirmDisconnect { tunnels, terminals, transfers, .. }) => {
            Some((*tunnels, *terminals, *transfers))
        }
        _ => None,
    }
}

#[test]
fn closing_a_tab_that_stops_nothing_disconnects_at_once() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    feed_tunnels(&mut harness, vec![info("other", "db", running()), info("alpha", "off", TunnelStatus::Stopped)]);

    assert_eq!(disconnects(&close_first_tab(&mut harness)), 1);
    assert!(harness.app.modal().is_none());
}

#[test]
fn closing_a_tab_with_a_running_tunnel_asks_first() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    feed_tunnels(&mut harness, vec![info("alpha", "db", running())]);

    assert_eq!(disconnects(&close_first_tab(&mut harness)), 0);
    assert_eq!(asked(&harness), Some((1, 0, 0)));
    assert!(harness.app.modal().unwrap().is_risky_to_accept());

    harness.press(Message::ModalDeclined);
    assert_eq!(disconnects(&harness.sent()), 0);

    close_first_tab(&mut harness);
    harness.press(Message::ModalAccepted);
    assert_eq!(disconnects(&harness.sent()), 1);
}

#[tokio::test]
async fn closing_a_tab_with_a_live_terminal_asks_first() {
    let mut harness = Harness::new();
    let _end = opened_remote(&mut harness).await;

    assert_eq!(disconnects(&close_first_tab(&mut harness)), 0);
    assert_eq!(asked(&harness), Some((0, 1, 0)));
}

#[test]
fn closing_a_tab_with_an_unfinished_transfer_asks_first() {
    use porthmos_core::transfer::rows::{QueueRow, RowKind, RowState};
    use porthmos_core::transfer::{Direction, TransferSnapshot};
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let row = |state, session_id| QueueRow {
        kind: RowKind::Single(1),
        label: "a".to_string(),
        direction: Direction::Upload,
        files_done: 0,
        files_total: 1,
        bytes_done: 25,
        bytes_total: 100,
        state,
        paused: false,
        session_id,
        failure: None,
    };
    let rows = vec![row(RowState::Running, Some(3)), row(RowState::Done, Some(3)), row(RowState::Running, Some(9))];
    harness.feed(Event::TransfersChanged(TransferSnapshot { rows, ..TransferSnapshot::default() }));

    assert_eq!(disconnects(&close_first_tab(&mut harness)), 0);
    assert_eq!(asked(&harness), Some((0, 0, 1)));
}

use crate::app::PanelSide;
use std::time::Duration;

use iced::keyboard::{Key, Modifiers, key::Named};
use porthmos_core::{Command, Entry, Event, Handover, Location, Severity, ShellSize, VfsPath};
use porthmos_term::{MouseButton, Side, TerminalEvent, ViewPoint};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::app::Message;
use crate::drawer::layout::{Direction, Layout, Toward};
use crate::drawer::pointer::PointerKind;
use crate::drawer::{DrawerView, Placement, TerminalSource, Wanted};
use crate::view::terminal_grid::PointerEvent;

use super::{ClipboardRequest, PASTE_CHUNK, PRIMARY_SELECTION, paste_chunks};
use crate::shortcuts::KeyPress;
use crate::testing::{Harness, ShellEnd, shell_pipe};
use crate::tools::Tool;

fn connect(harness: &mut Harness, session: u64, name: &str, folder: &str) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: false });
    let path = VfsPath::new(folder);
    let entries: Vec<Entry> = Vec::new();
    harness.feed(Event::Listed { location: Location::Session(session), path, entries });
}

fn requested_id(harness: &mut Harness) -> u64 {
    harness
        .sent()
        .into_iter()
        .find_map(|command| match command {
            Command::OpenTerminal { id, .. } => Some(id),
            _ => None,
        })
        .expect("an OpenTerminal command")
}

fn open_remote(harness: &mut Harness, session: u64) -> (u64, ShellEnd) {
    harness.app.open_embedded_terminal(TerminalSource::Remote(session));
    let id = requested_id(harness);
    let (stream, end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session, stream: Handover::new(stream) });
    (id, end)
}

async fn read_text(end: &mut ShellEnd, length: usize) -> String {
    let mut bytes = vec![0u8; length];
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_exact(&mut bytes))
        .await
        .expect("bytes within two seconds")
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[tokio::test]
async fn requesting_a_remote_terminal_sends_open_terminal() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");

    harness.app.open_embedded_terminal(TerminalSource::Remote(3));

    let sent: Vec<Command> =
        harness.sent().into_iter().filter(|command| matches!(command, Command::OpenTerminal { .. })).collect();
    assert!(
        matches!(
            sent.as_slice(),
            [Command::OpenTerminal { session: 3, size: ShellSize { columns: 80, rows: 24 }, .. }]
        ),
        "{sent:?}"
    );
    assert!(harness.app.drawer().open && harness.app.drawer().focused);
}

#[tokio::test]
async fn a_remote_terminal_starts_in_the_panel_directory_with_a_quoted_cd() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/my data/it's");

    let (_id, mut end) = open_remote(&mut harness, 3);

    let expected = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/my data/it's"));
    assert_eq!(read_text(&mut end, expected.len()).await, expected);
    assert!(harness.app.drawer().active_pane().is_some());
    assert!(harness.app.drawer().wanted.is_empty());
}

#[tokio::test]
async fn a_stale_opened_event_is_dropped_and_closes_the_stream() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let wanted = requested_id(&mut harness);
    let (stream, mut end) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: wanted + 40, session: 3, stream: Handover::new(stream) });

    assert!(harness.app.drawer().active_pane().is_none());
    let mut buffer = [0u8; 1];
    let count = tokio::time::timeout(Duration::from_secs(2), end.from_client.read(&mut buffer)).await.unwrap().unwrap();
    assert_eq!(count, 0);
    assert!(!harness.app.drawer().wanted.is_empty());
}

fn close_active_tab(harness: &mut Harness) {
    let id = harness.app.drawer().active_pane().expect("an active tab").id;
    harness.press(Message::TerminalTabClosed(id));
}

fn tab_ids(harness: &Harness) -> Vec<u64> {
    harness.app.drawer().tabs.iter().map(|tab| tab.id).collect()
}

fn requested_ids(harness: &mut Harness) -> Vec<(u64, u64)> {
    harness
        .sent()
        .into_iter()
        .filter_map(|command| match command {
            Command::OpenTerminal { id, session, .. } => Some((id, session)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn opening_twice_keeps_both_tabs_and_activates_the_new_one() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _first_end) = open_remote(&mut harness, 3);
    let (second, _second_end) = open_remote(&mut harness, 3);

    assert_eq!(tab_ids(&harness), vec![first, second]);
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, second);
    assert!(harness.app.drawer().wanted.is_empty());
}

#[tokio::test]
async fn a_new_tab_uses_the_active_tabs_source_and_directory() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _end) = open_remote(&mut harness, 3);
    connect(&mut harness, 4, "beta", "/other");

    harness.press(Message::TerminalNewTab);

    assert_eq!(requested_ids(&mut harness).iter().map(|(_, session)| *session).collect::<Vec<_>>(), vec![3]);
}

#[tokio::test]
async fn a_new_tab_without_any_tab_opens_for_the_active_pane() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.feed(Event::SessionCapabilities {
        session: 3,
        preserves_times: false,
        embedded_shell: true,
        can_exec: false,
    });

    harness.press(Message::TerminalNewTab);

    assert_eq!(requested_ids(&mut harness).iter().map(|(_, session)| *session).collect::<Vec<_>>(), vec![3]);
}

#[tokio::test]
async fn closing_the_active_tab_activates_its_neighbour() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);
    let (third, _c) = open_remote(&mut harness, 3);
    harness.press(Message::TerminalTabSelected(second));

    harness.press(Message::TerminalTabClosed(second));

    assert_eq!(tab_ids(&harness), vec![first, third]);
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, third);
}

#[tokio::test]
async fn closing_the_last_tab_in_the_row_activates_the_new_last() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalTabClosed(second));

    assert_eq!(harness.app.drawer().active_pane().unwrap().id, first);
}

#[tokio::test]
async fn closing_a_background_tab_keeps_the_active_one() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalTabClosed(first));

    assert_eq!(harness.app.drawer().active_pane().unwrap().id, second);
    assert_eq!(tab_ids(&harness), vec![second]);
}

#[tokio::test]
async fn closing_the_last_tab_closes_the_drawer() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalTabClosed(id));

    assert!(harness.app.drawer().tabs.is_empty() && !harness.app.drawer().open && !harness.app.drawer().focused);
}

#[tokio::test]
async fn closing_a_pending_tab_ignores_its_late_open() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _end) = open_remote(&mut harness, 3);
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let pending = requested_id(&mut harness);

    harness.press(Message::TerminalTabClosed(pending));
    let (stream, _late) = shell_pipe();
    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });

    assert_eq!(harness.app.drawer().tabs.len(), 1);
    assert!(harness.app.drawer().wanted.is_empty());
}

#[tokio::test]
async fn closing_a_tab_closes_its_shell_channel() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _a) = open_remote(&mut harness, 3);
    let (second, mut end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalTabClosed(second));

    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_to_end(&mut rest)).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_session_ending_ends_every_tab_of_that_session_only() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    connect(&mut harness, 4, "beta", "/srv/other");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);
    let (third, _c) = open_remote(&mut harness, 4);

    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });

    let exited: Vec<(u64, bool)> =
        harness.app.drawer().panes.iter().map(|pane| (pane.id, pane.exited.is_some())).collect();
    assert_eq!(exited, vec![(first, true), (second, true), (third, false)]);
}

#[tokio::test]
async fn open_results_arriving_out_of_order_land_on_their_own_entries() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let ids: Vec<u64> = requested_ids(&mut harness).into_iter().map(|(id, _)| id).collect();
    let (stream, _end) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: ids[1], session: 3, stream: Handover::new(stream) });

    assert_eq!(tab_ids(&harness), vec![ids[1]]);
    assert_eq!(harness.app.drawer().wanted.iter().map(|wanted| wanted.id).collect::<Vec<_>>(), vec![ids[0]]);
}

#[tokio::test]
async fn an_open_failure_removes_only_its_own_pending_entry() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let ids: Vec<u64> = requested_ids(&mut harness).into_iter().map(|(id, _)| id).collect();

    harness.feed(Event::TerminalOpenFailed { id: ids[0], message: "refused".into() });

    assert_eq!(harness.app.drawer().wanted.iter().map(|wanted| wanted.id).collect::<Vec<_>>(), vec![ids[1]]);
}

#[tokio::test]
async fn search_and_gesture_belong_to_their_tab() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    open_search(&mut harness);
    type_query(&mut harness, "abc");
    let (second, _b) = open_remote(&mut harness, 3);

    assert!(!harness.app.drawer().search().open && harness.app.drawer().search().query.is_empty());

    harness.press(Message::TerminalTabSelected(first));
    assert_eq!(harness.app.drawer().search().query, "abc");
    harness.press(Message::TerminalTabSelected(second));
    assert!(harness.app.drawer().search().query.is_empty());
}

#[tokio::test]
async fn stepping_through_tabs_wraps_around() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    harness.press(Message::ActionRequested(crate::shortcuts::Action::TerminalNextTab));
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, first);
    harness.press(Message::ActionRequested(crate::shortcuts::Action::TerminalPreviousTab));
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, second);
}

#[tokio::test]
async fn selecting_a_tab_focuses_the_drawer() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (_second, _b) = open_remote(&mut harness, 3);
    chord(&mut harness);
    assert!(!harness.app.drawer().focused);

    harness.press(Message::TerminalTabSelected(first));

    assert!(harness.app.drawer().focused);
}

#[tokio::test]
async fn the_exit_event_marks_the_tab_exited_and_keeps_it() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalEventReceived(id, TerminalEvent::Exited(Some(2))));

    let tab = harness.app.drawer().active_pane().expect("the tab stays visible");
    assert_eq!(tab.exited, Some(Some(2)));
}

#[tokio::test]
async fn a_title_event_renames_the_tab() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalEventReceived(id, TerminalEvent::Title("vim".into())));

    assert_eq!(harness.app.drawer().active_pane().unwrap().title, "vim");
}

#[tokio::test]
async fn events_for_another_terminal_are_ignored() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalEventReceived(id + 1, TerminalEvent::Exited(Some(1))));

    assert_eq!(harness.app.drawer().active_pane().unwrap().exited, None);
}

#[tokio::test]
async fn disconnecting_the_session_marks_its_terminal_exited() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_id, _end) = open_remote(&mut harness, 3);

    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });

    assert_eq!(harness.app.drawer().active_pane().unwrap().exited, Some(None));
}

#[tokio::test]
async fn a_failed_open_pushes_an_error_notice_and_clears_wanted() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let id = requested_id(&mut harness);

    harness.feed(Event::TerminalOpenFailed { id, message: "refused".into() });

    assert!(harness.app.drawer().wanted.is_empty());
    let notice = harness.app.notices().last().expect("a notice");
    assert_eq!((notice.severity, notice.message.to_string()), (Severity::Error, "refused".to_string()));
}

#[tokio::test]
async fn closing_the_terminal_drops_the_tab_and_the_channel() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_id, mut end) = open_remote(&mut harness, 3);

    close_active_tab(&mut harness);

    assert!(
        harness.app.drawer().active_pane().is_none() && !harness.app.drawer().open && !harness.app.drawer().focused
    );
    let skipped = read_text(&mut end, 0).await;
    assert!(skipped.is_empty());
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_to_end(&mut rest)).await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_local_terminal_runs_in_the_local_panel_directory() {
    let mut harness = Harness::new();
    let scratch = tempfile::tempdir().unwrap();
    let folder = porthmos_core::from_os_path(&scratch.path().canonicalize().unwrap());
    let wanted = Wanted {
        id: 1,
        source: TerminalSource::Local,
        directory: Some(folder.clone()),
        placement: crate::drawer::Placement::NewTab,
    };
    harness.app.start_local_terminal(wanted);
    let tab = harness.app.drawer().active_pane().expect("a local terminal starts at once");
    tab.session.as_ref().unwrap().write(b"pwd\n".to_vec());

    let expected = folder.to_string_lossy().into_owned();
    let mut seen = Vec::new();
    for _ in 0..100 {
        let snapshot = tab.snapshot().unwrap();
        seen = (0..snapshot.size.rows).map(|row| snapshot.row_text(row)).collect();
        if seen.iter().any(|line| line.trim_end() == expected) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the working directory {expected:?} never appeared; the screen shows {seen:?}");
}

fn press_key(harness: &mut Harness, key: Key, modifiers: Modifiers) {
    let text = match &key {
        Key::Character(text) => Some(text.to_string()),
        Key::Named(Named::Space) => Some(" ".to_string()),
        _ => None,
    };
    harness.press(Message::KeyPressed(KeyPress { key: key.clone(), modified_key: key, modifiers, text }));
}

fn chord(harness: &mut Harness) {
    press_key(harness, Key::Named(Named::Space), Modifiers::CTRL | Modifiers::SHIFT);
}

fn palette_is_open(harness: &Harness) -> bool {
    matches!(harness.app.tool(), Some(Tool::Palette(_)))
}

async fn expect_silence(end: &mut ShellEnd) {
    let mut buffer = [0u8; 1];
    let waited = tokio::time::timeout(Duration::from_millis(150), end.from_client.read(&mut buffer)).await;
    assert!(waited.is_err(), "nothing should have been written, got {buffer:?}");
}

async fn opened_and_ready(harness: &mut Harness) -> (u64, ShellEnd) {
    connect(harness, 3, "alpha", "/srv/data");
    let (id, mut end) = open_remote(harness, 3);
    let cd = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/data"));
    read_text(&mut end, cd.len()).await;
    (id, end)
}

#[tokio::test]
async fn a_focused_terminal_receives_ctrl_p_instead_of_opening_the_palette() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    press_key(&mut harness, Key::Character("p".into()), Modifiers::CTRL);

    assert_eq!(read_text(&mut end, 1).await.as_bytes(), [0x10]);
    assert!(!palette_is_open(&harness));
}

#[tokio::test]
async fn the_chord_returns_focus_and_the_next_key_runs_a_shortcut() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    chord(&mut harness);
    press_key(&mut harness, Key::Character("p".into()), Modifiers::CTRL);

    assert!(!harness.app.drawer().focused);
    assert!(harness.app.drawer().open);
    assert!(palette_is_open(&harness));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn the_chord_focuses_an_open_but_unfocused_drawer() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    chord(&mut harness);

    chord(&mut harness);

    assert!(harness.app.drawer().focused);
}

#[tokio::test]
async fn an_unfocused_drawer_leaves_every_key_to_the_file_panes() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    chord(&mut harness);

    press_key(&mut harness, Key::Character("x".into()), Modifiers::empty());

    expect_silence(&mut end).await;
}

#[tokio::test]
async fn keys_after_the_shell_exited_go_to_the_file_panes_and_write_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    harness.press(Message::TerminalEventReceived(id, TerminalEvent::Exited(Some(0))));

    press_key(&mut harness, Key::Character("p".into()), Modifiers::CTRL);

    assert!(palette_is_open(&harness));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn toggling_the_drawer_hides_and_shows_it_without_ending_the_terminal() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;

    harness.app.toggle_terminal();
    assert!(
        !harness.app.drawer().open && !harness.app.drawer().focused && harness.app.drawer().active_pane().is_some()
    );

    harness.app.toggle_terminal();
    assert!(harness.app.drawer().open && harness.app.drawer().focused);
}

#[tokio::test]
async fn a_resize_report_resizes_the_session_once_per_distinct_size() {
    let mut harness = Harness::new();
    let (id, end) = opened_and_ready(&mut harness).await;
    let size = porthmos_term::TermSize::clamped(100, 30);

    harness.press(Message::TerminalResized(id, size));
    harness.press(Message::TerminalResized(id, size));
    harness.press(Message::TerminalResized(id + 1, porthmos_term::TermSize::clamped(10, 10)));

    assert_eq!(*end.sizes.lock().unwrap(), vec![ShellSize { columns: 100, rows: 30 }]);
    assert_eq!(harness.app.drawer().active_pane().unwrap().size, size);
}

#[tokio::test]
async fn an_open_drawer_shrinks_the_file_list() {
    let mut harness = Harness::new();
    let closed = harness.app.list_height();

    harness.app.toggle_terminal();

    assert!(harness.app.list_height() < closed);
    harness.app.toggle_terminal();
    assert_eq!(harness.app.list_height(), closed);
}

#[tokio::test]
async fn a_folder_name_with_control_bytes_is_never_typed_into_the_remote_shell() {
    for name in ["/srv/x\u{3}id>~/pwned\r", "/srv/a\nb", "/srv/\u{15}x", "/srv/\u{1b}[2J", "/srv/bad\u{fffd}name"] {
        let mut harness = Harness::new();
        connect(&mut harness, 3, "alpha", name);

        let (_id, mut end) = open_remote(&mut harness, 3);

        expect_silence(&mut end).await;
        assert!(harness.app.drawer().active_pane().is_some(), "{name:?}");
        let notice = harness.app.notices().last().expect("a notice about the folder");
        assert_eq!(notice.severity, Severity::Warning, "{name:?}");
    }
}

#[tokio::test]
async fn disconnecting_the_session_closes_the_remote_channel_and_keeps_the_last_screen() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });

    let mut buffer = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(2), end.from_client.read(&mut buffer))
        .await
        .expect("the server end must see the channel close");
    assert_eq!(read.unwrap(), 0);
    let tab = harness.app.drawer().active_pane().unwrap();
    assert!(tab.session.is_none());
    assert!(tab.snapshot().is_some());
}

#[tokio::test]
async fn a_terminal_opened_after_its_session_disconnected_is_dropped() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    let id = requested_id(&mut harness);

    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });
    let (stream, mut end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: Handover::new(stream) });

    assert!(harness.app.drawer().active_pane().is_none());
    assert!(harness.app.drawer().wanted.is_empty());
    let mut buffer = [0u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(2), end.from_client.read(&mut buffer)).await;
    assert_eq!(read.expect("the stream must be closed").unwrap(), 0);
}

#[tokio::test]
async fn keys_typed_while_the_remote_terminal_is_opening_are_not_sent_to_the_file_panes() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));
    harness.sent();

    press_key(&mut harness, Key::Character("p".into()), Modifiers::CTRL);
    press_key(&mut harness, Key::Named(Named::Enter), Modifiers::empty());
    press_key(&mut harness, Key::Named(Named::F8), Modifiers::empty());

    assert!(!palette_is_open(&harness));
    assert_eq!(harness.sent(), vec![]);
    assert!(harness.app.modals.is_empty());
}

#[tokio::test]
async fn the_chord_unfocuses_a_drawer_whose_terminal_is_still_opening() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    harness.app.open_embedded_terminal(TerminalSource::Remote(3));

    chord(&mut harness);

    assert!(!harness.app.drawer().focused);
}

#[tokio::test]
async fn overlays_opened_with_the_mouse_keep_their_keys_from_the_terminal() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    assert!(harness.app.terminal_has_keys());

    harness.app.more_open = true;
    assert!(!harness.app.terminal_has_keys());
    harness.app.more_open = false;

    harness.app.filtering = Some(crate::app::PanelSide::Local);
    assert!(!harness.app.terminal_has_keys());
}

#[test]
fn the_open_failure_text_is_translated_and_carries_the_error() {
    let text = porthmos_core::i18n::text_with("gui.terminal.open_failed", &[("error", "no pty")]);

    assert!(text.contains("no pty") && !text.contains("gui.terminal"), "{text}");
}

#[tokio::test]
async fn opening_a_terminal_closes_the_path_editor_so_it_gets_the_keys() {
    let mut harness = Harness::new();
    harness.press(Message::PathEditStarted(crate::app::PanelSide::Local));
    assert!(harness.app.path_edit().is_some());

    harness.app.open_embedded_terminal(TerminalSource::Local);

    assert!(harness.app.path_edit().is_none());
    assert!(harness.app.terminal_has_keys());
}

#[tokio::test]
async fn focusing_the_terminal_dismisses_menus_and_the_filter() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    chord(&mut harness);
    harness.app.more_open = true;
    harness.app.filtering = Some(crate::app::PanelSide::Local);
    harness.app.filter_text = "abc".to_string();

    harness.app.focus_terminal();

    assert!(!harness.app.more_open && harness.app.filtering.is_none() && harness.app.filter_text.is_empty());
    assert!(harness.app.terminal_has_keys());
}

#[tokio::test]
async fn clicking_the_terminal_focuses_it_and_leaves_path_editing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    chord(&mut harness);
    harness.press(Message::PathEditStarted(crate::app::PanelSide::Local));

    harness.press(Message::TerminalPointer(id, press(0, 0, 1)));
    press_key(&mut harness, Key::Character("x".into()), Modifiers::empty());

    assert!(harness.app.drawer().focused);
    assert!(harness.app.path_edit().is_none());
    assert_eq!(read_text(&mut end, 1).await, "x");
}

fn pointer(kind: PointerKind, row: u16, column: u16, side: Side, clicks: u8, lines: i32) -> PointerEvent {
    PointerEvent { kind, point: ViewPoint { row, column }, side, clicks, lines }
}

fn press(row: u16, column: u16, clicks: u8) -> PointerEvent {
    pointer(PointerKind::Press(MouseButton::Left), row, column, Side::Left, clicks, 0)
}

fn drag(row: u16, column: u16) -> PointerEvent {
    pointer(PointerKind::Move { dragging: true }, row, column, Side::Right, 0, 0)
}

fn release(row: u16, column: u16) -> PointerEvent {
    pointer(PointerKind::Release(MouseButton::Left), row, column, Side::Right, 0, 0)
}

fn wheel(lines: i32) -> PointerEvent {
    pointer(PointerKind::Wheel, 0, 0, Side::Left, 0, lines)
}

fn print(harness: &Harness, text: &str) {
    let tab = harness.app.drawer().active_pane().unwrap();
    tab.session.as_ref().unwrap().with_terminal(|terminal| terminal.feed(text.as_bytes()));
}

fn selected(harness: &Harness) -> Option<String> {
    let tab = harness.app.drawer().active_pane().unwrap();
    tab.session.as_ref().unwrap().with_terminal(|terminal| terminal.selected_text())
}

fn offset(harness: &Harness) -> usize {
    harness.app.drawer().active_pane().unwrap().snapshot().unwrap().display_offset
}

async fn read_bytes(end: &mut ShellEnd, length: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; length];
    tokio::time::timeout(Duration::from_secs(5), end.from_client.read_exact(&mut bytes))
        .await
        .expect("bytes within five seconds")
        .unwrap();
    bytes
}

#[tokio::test]
async fn the_first_click_on_an_unfocused_drawer_only_focuses_it() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    chord(&mut harness);

    harness.app.route_pointer(id, press(0, 0, 1));

    assert!(harness.app.drawer().focused);
    assert_eq!(selected(&harness), None);
    expect_silence(&mut end).await;

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 4));
    assert_eq!(selected(&harness), Some("hello".to_string()));
}

#[tokio::test]
async fn dragging_selects_and_the_release_offers_the_primary_selection() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 4));
    let outcome = harness.app.route_pointer(id, release(0, 4));

    assert_eq!(selected(&harness), Some("hello".to_string()));
    let expected =
        if PRIMARY_SELECTION { ClipboardRequest::WritePrimary("hello".to_string()) } else { ClipboardRequest::None };
    assert_eq!(outcome, expected);
}

#[tokio::test]
async fn a_double_click_selects_a_word_and_a_triple_click_a_line() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");

    harness.app.route_pointer(id, press(0, 7, 2));
    assert_eq!(selected(&harness), Some("world".to_string()));

    harness.app.route_pointer(id, press(0, 7, 3));
    assert_eq!(selected(&harness), Some("hello world\n".to_string()));
}

#[tokio::test]
async fn alt_drag_selects_a_block() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "abcd\r\nefgh\r\n");
    harness.app.modifiers = Modifiers::ALT;

    harness.app.route_pointer(id, press(0, 1, 1));
    harness.app.route_pointer(id, drag(1, 2));

    assert_eq!(selected(&harness), Some("bc\nfg".to_string()));
}

#[tokio::test]
async fn a_press_and_release_on_one_cell_clears_the_selection() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));
    assert!(selected(&harness).is_some());

    harness.app.route_pointer(id, press(0, 3, 1));
    let outcome =
        harness.app.route_pointer(id, pointer(PointerKind::Release(MouseButton::Left), 0, 3, Side::Left, 0, 0));

    assert_eq!(selected(&harness), None);
    assert_eq!(outcome, ClipboardRequest::None);
}

#[tokio::test]
async fn a_program_that_asked_for_the_mouse_gets_press_and_release_bytes() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1000h\x1b[?1006h");

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, pointer(PointerKind::Release(MouseButton::Left), 0, 0, Side::Left, 0, 0));

    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[<0;1;1M");
    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[<0;1;1m");
    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn shift_bypasses_reporting_and_selects_instead() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1000h\x1b[?1006hhello world");
    harness.app.modifiers = Modifiers::SHIFT;

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 4));

    assert_eq!(selected(&harness), Some("hello".to_string()));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn the_wheel_scrolls_the_history_and_typing_returns_to_the_bottom() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    for number in 0..100 {
        print(&harness, &format!("row {number}\r\n"));
    }

    harness.app.route_pointer(id, wheel(5));
    assert_eq!(offset(&harness), 5);
    harness.app.route_pointer(id, wheel(-2));
    assert_eq!(offset(&harness), 3);

    press_key(&mut harness, Key::Character("a".into()), Modifiers::empty());
    assert_eq!(offset(&harness), 0);
    assert_eq!(read_text(&mut end, 1).await, "a");
}

#[tokio::test]
async fn typing_clears_the_selection() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));
    assert!(selected(&harness).is_some());

    press_key(&mut harness, Key::Character("a".into()), Modifiers::empty());

    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn the_wheel_on_the_alternate_screen_sends_arrow_keys() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1049h");

    harness.app.route_pointer(id, wheel(3));
    harness.app.route_pointer(id, wheel(-1));

    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[A\x1b[A\x1b[A");
    assert_eq!(read_bytes(&mut end, 3).await, b"\x1b[B");
}

#[tokio::test]
async fn a_middle_click_asks_for_the_primary_selection() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    let outcome =
        harness.app.route_pointer(id, pointer(PointerKind::Press(MouseButton::Middle), 0, 0, Side::Left, 1, 0));

    assert_eq!(outcome, ClipboardRequest::ReadPrimary);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn pasted_text_goes_through_the_bracketed_paste_encoding() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?2004h");

    harness.app.terminal_pasted(id, Some("ls\n".to_string()));

    assert_eq!(read_bytes(&mut end, 15).await, b"\x1b[200~ls\n\x1b[201~");
}

#[tokio::test]
async fn pasting_escape_sequences_never_writes_them_in_either_mode() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    harness.app.terminal_pasted(id, Some("a\x1b[31mb\u{85}c".to_string()));
    harness.press(Message::ModalAccepted);
    assert_eq!(read_bytes(&mut end, 7).await, b"a[31mbc");
    print(&harness, "\x1b[?2004h");
    harness.app.terminal_pasted(id, Some("x\x1b[201~y".to_string()));

    assert_eq!(read_bytes(&mut end, 19).await, b"\x1b[200~x[201~y\x1b[201~");
}

#[tokio::test]
async fn a_huge_paste_arrives_complete_and_in_order() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    let text: String = (0..1_048_576usize).map(|index| char::from(b'a' + (index % 26) as u8)).collect();

    harness.app.terminal_pasted(id, Some(text.clone()));

    assert_eq!(read_bytes(&mut end, text.len()).await, text.into_bytes());
}

#[test]
fn paste_chunks_never_exceed_the_chunk_size_and_keep_every_byte() {
    let bytes: Vec<u8> = (0..(PASTE_CHUNK * 2 + 5)).map(|index| index as u8).collect();

    let chunks = paste_chunks(&bytes);

    assert!(chunks.iter().all(|chunk| !chunk.is_empty() && chunk.len() <= PASTE_CHUNK));
    assert_eq!(chunks.concat(), bytes);
    assert!(paste_chunks(&[]).is_empty());
}

#[tokio::test]
async fn a_paste_for_a_closed_or_replaced_tab_is_dropped() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    close_active_tab(&mut harness);

    harness.app.terminal_pasted(id, Some("late".to_string()));
    harness.app.terminal_pasted(id + 5, Some("other".to_string()));
    harness.app.terminal_pasted(id, None);
    harness.app.terminal_pasted(id, Some(String::new()));

    assert!(harness.app.drawer().active_pane().is_none());
}

#[tokio::test]
async fn selection_and_scroll_still_work_after_the_shell_exited_but_reporting_does_not() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1000hhello world");
    harness.press(Message::TerminalEventReceived(id, TerminalEvent::Exited(Some(0))));

    harness.app.route_pointer(id, press(0, 0, 1));
    expect_silence(&mut end).await;

    harness.app.modifiers = Modifiers::SHIFT;
    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 4));
    assert_eq!(selected(&harness), Some("hello".to_string()));
}

#[tokio::test]
async fn pointer_events_for_another_terminal_are_ignored() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello");

    let outcome = harness.app.route_pointer(id + 1, press(0, 0, 2));

    assert_eq!(outcome, ClipboardRequest::None);
    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn the_clipboard_event_from_a_program_changes_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello");

    harness.press(Message::TerminalEventReceived(id, TerminalEvent::ClipboardStore("secret".to_string())));

    assert_eq!(selected(&harness), None);
    expect_silence(&mut end).await;
}

fn ctrl_shift(harness: &mut Harness, letter: &str) -> iced::Task<Message> {
    let key = Key::Character(letter.into());
    harness.app.update(Message::KeyPressed(KeyPress {
        key: key.clone(),
        modified_key: key,
        modifiers: Modifiers::CTRL | Modifiers::SHIFT,
        text: None,
    }))
}

#[tokio::test]
async fn ctrl_shift_c_copies_the_selection_and_never_sends_ctrl_c() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));

    let task = ctrl_shift(&mut harness, "c");

    assert!(task.units() > 0);
    assert_eq!(harness.app.terminal_copy_text(), Some("hello".to_string()));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn ctrl_shift_c_without_a_selection_does_nothing() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    let task = ctrl_shift(&mut harness, "c");

    assert_eq!(task.units(), 0);
    assert_eq!(harness.app.terminal_copy_text(), None);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn ctrl_shift_v_asks_for_the_clipboard_and_writes_nothing_itself() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    let task = ctrl_shift(&mut harness, "v");

    assert!(task.units() > 0);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn shift_page_up_and_down_scroll_the_history_and_send_nothing() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    for number in 0..100 {
        print(&harness, &format!("row {number}\r\n"));
    }

    press_key(&mut harness, Key::Named(Named::PageUp), Modifiers::SHIFT);
    let up = offset(&harness);
    press_key(&mut harness, Key::Named(Named::PageDown), Modifiers::SHIFT);

    assert!(up > 10, "{up}");
    assert!(offset(&harness) < up);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn the_chords_leave_an_unfocused_drawer_alone() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));
    chord(&mut harness);

    let task = ctrl_shift(&mut harness, "c");

    assert_eq!(task.units(), 0);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn the_palette_copy_action_copies_the_selection() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));

    let task = harness.app.update(Message::ActionRequested(crate::shortcuts::Action::TerminalCopy));

    assert!(task.units() > 0);
}

fn selected_rows(harness: &Harness) -> Vec<u16> {
    let snapshot = harness.app.drawer().active_pane().unwrap().snapshot().unwrap();
    let columns = usize::from(snapshot.size.columns);
    (0..snapshot.size.rows)
        .filter(|row| snapshot.cells[usize::from(*row) * columns..][..columns].iter().any(|cell| cell.selected))
        .collect()
}

fn open_search(harness: &mut Harness) {
    let _ = ctrl_shift(harness, "f");
}

fn type_query(harness: &mut Harness, query: &str) {
    harness.press(Message::TerminalSearchTyped(query.to_string()));
}

#[tokio::test]
async fn ctrl_shift_f_opens_the_search_bar_and_takes_the_keys() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    let task = ctrl_shift(&mut harness, "f");
    press_key(&mut harness, Key::Character("x".into()), Modifiers::empty());

    assert!(harness.app.drawer().search().open);
    assert!(task.units() > 0);
    assert!(!harness.app.terminal_has_keys());
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn typing_a_query_selects_the_first_match() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "alpha beta gamma");
    open_search(&mut harness);

    type_query(&mut harness, "beta");

    assert_eq!(selected(&harness), Some("beta".to_string()));
    assert!(!harness.app.drawer().search().missed);
}

#[tokio::test]
async fn next_and_previous_walk_the_matches_and_wrap() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "ab\r\nab\r\nab\r\n");
    open_search(&mut harness);

    type_query(&mut harness, "ab");
    assert_eq!(selected_rows(&harness), vec![0]);
    harness.press(Message::TerminalSearchNext);
    assert_eq!(selected_rows(&harness), vec![1]);
    harness.press(Message::TerminalSearchNext);
    assert_eq!(selected_rows(&harness), vec![2]);
    harness.press(Message::TerminalSearchNext);
    assert_eq!(selected_rows(&harness), vec![0]);
    harness.press(Message::TerminalSearchPrevious);
    assert_eq!(selected_rows(&harness), vec![2]);
}

#[tokio::test]
async fn submitting_means_next_and_shift_submit_means_previous() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "ab\r\nab\r\nab\r\n");
    open_search(&mut harness);
    type_query(&mut harness, "ab");

    harness.press(Message::TerminalSearchSubmitted);
    assert_eq!(selected_rows(&harness), vec![1]);
    harness.app.modifiers = Modifiers::SHIFT;
    harness.press(Message::TerminalSearchSubmitted);
    assert_eq!(selected_rows(&harness), vec![0]);
}

#[tokio::test]
async fn a_single_match_does_not_loop_or_miss() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "only one here");
    open_search(&mut harness);
    type_query(&mut harness, "only");

    harness.press(Message::TerminalSearchNext);
    harness.press(Message::TerminalSearchNext);

    assert_eq!(selected(&harness), Some("only".to_string()));
    assert!(!harness.app.drawer().search().missed);
}

#[tokio::test]
async fn a_missing_query_is_flagged_and_clears_the_selection() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "alpha beta");
    open_search(&mut harness);
    type_query(&mut harness, "beta");
    assert!(selected(&harness).is_some());

    type_query(&mut harness, "zzz");

    assert!(harness.app.drawer().search().missed);
    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn an_empty_query_clears_the_selection_without_error() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "alpha beta");
    open_search(&mut harness);
    type_query(&mut harness, "beta");

    type_query(&mut harness, "");
    harness.press(Message::TerminalSearchNext);
    harness.press(Message::TerminalSearchPrevious);

    assert_eq!(selected(&harness), None);
    assert!(!harness.app.drawer().search().missed);
}

#[tokio::test]
async fn regex_metacharacters_are_searched_literally() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "axb(c\r\na.b(c");
    open_search(&mut harness);

    type_query(&mut harness, "a.b(c");

    assert_eq!(selected_rows(&harness), vec![1]);
}

#[tokio::test]
async fn a_query_with_a_newline_matches_nothing_and_does_not_panic() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "a\r\nb");
    open_search(&mut harness);

    type_query(&mut harness, "a\nb");

    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn escape_closes_the_bar_and_returns_the_keys() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);

    press_key(&mut harness, Key::Named(Named::Escape), Modifiers::empty());

    assert!(!harness.app.drawer().search().open);
    assert!(harness.app.terminal_has_keys());
    press_key(&mut harness, Key::Character("a".into()), Modifiers::empty());
    assert_eq!(read_text(&mut end, 1).await, "a");
}

#[tokio::test]
async fn hiding_the_drawer_keeps_the_query_and_closing_the_tab_drops_it() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);
    type_query(&mut harness, "abc");

    harness.app.toggle_terminal();
    assert!(!harness.app.drawer().search().open);
    assert_eq!(harness.app.drawer().search().query, "abc");

    harness.app.toggle_terminal();
    open_search(&mut harness);
    close_active_tab(&mut harness);
    assert!(!harness.app.drawer().search().open);
    assert_eq!(harness.app.drawer().search().query, "");
}

#[tokio::test]
async fn clicking_the_terminal_closes_the_bar() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);

    harness.app.route_pointer(id, press(0, 0, 1));

    assert!(!harness.app.drawer().search().open);
    assert!(harness.app.drawer().focused);
}

#[tokio::test]
async fn a_search_in_a_large_scrollback_finishes() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    for number in 0..12_000 {
        print(&harness, &format!("line {number:05}\r\n"));
    }
    open_search(&mut harness);
    let started = std::time::Instant::now();

    type_query(&mut harness, "line 00042");
    harness.press(Message::TerminalSearchNext);
    type_query(&mut harness, "no such text");

    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
}

#[tokio::test]
async fn a_match_in_the_history_scrolls_into_view() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    for number in 0..100 {
        print(&harness, &format!("row {number:03}\r\n"));
    }
    open_search(&mut harness);

    type_query(&mut harness, "row 003");

    assert!(offset(&harness) > 0);
    assert_eq!(selected(&harness), Some("row 003".to_string()));
}

#[tokio::test]
async fn the_search_action_opens_the_bar_from_the_palette() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;

    let task = harness.app.update(Message::ActionRequested(crate::shortcuts::Action::TerminalSearch));

    assert!(harness.app.drawer().search().open);
    assert!(task.units() > 0);
}

fn reporting_on(harness: &Harness, extra: &str) {
    print(harness, &format!("\x1b[?1000h\x1b[?1006h{extra}"));
}

#[tokio::test]
async fn the_rest_of_a_focusing_click_neither_selects_nor_reports() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));
    chord(&mut harness);
    assert_eq!(selected(&harness), Some("hello".to_string()));

    harness.app.route_pointer(id, press(0, 8, 1));
    harness.app.route_pointer(id, drag(0, 10));
    let outcome = harness.app.route_pointer(id, release(0, 10));

    assert!(harness.app.drawer().focused);
    assert_eq!(selected(&harness), Some("hello".to_string()));
    assert_eq!(outcome, ClipboardRequest::None);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn the_rest_of_a_focusing_click_is_not_reported_to_a_program_either() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    reporting_on(&harness, "");
    chord(&mut harness);

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 3));
    harness.app.route_pointer(id, pointer(PointerKind::Release(MouseButton::Left), 0, 3, Side::Left, 0, 0));
    expect_silence(&mut end).await;

    harness.app.route_pointer(id, press(0, 0, 1));
    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[<0;1;1M");
}

#[tokio::test]
async fn a_reported_press_keeps_reporting_when_shift_is_pressed_mid_drag() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    reporting_on(&harness, "hello");
    print(&harness, "\x1b[?1002h");

    harness.app.route_pointer(id, press(0, 0, 1));
    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[<0;1;1M");
    harness.app.modifiers = Modifiers::SHIFT;
    harness.app.route_pointer(id, drag(0, 2));
    harness.app.route_pointer(id, release(0, 2));

    assert_eq!(selected(&harness), None);
    let motion = read_bytes(&mut end, 10).await;
    assert!(motion.starts_with(b"\x1b[<"), "{motion:?}");
    assert_eq!(read_bytes(&mut end, 1).await.len(), 1);
}

#[tokio::test]
async fn a_selecting_press_keeps_selecting_when_shift_is_released_mid_drag() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    reporting_on(&harness, "hello world");
    harness.app.modifiers = Modifiers::SHIFT;

    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.modifiers = Modifiers::empty();
    harness.app.route_pointer(id, drag(0, 4));
    harness.app.route_pointer(id, release(0, 4));

    assert_eq!(selected(&harness), Some("hello".to_string()));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn a_middle_button_drag_is_reported_with_that_button_in_drag_mode() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    reporting_on(&harness, "\x1b[?1002h");

    harness.app.route_pointer(id, pointer(PointerKind::Press(MouseButton::Middle), 0, 0, Side::Left, 1, 0));
    assert_eq!(read_bytes(&mut end, 9).await, b"\x1b[<1;1;1M");
    harness.app.route_pointer(id, drag(0, 4));

    assert_eq!(read_bytes(&mut end, 10).await, b"\x1b[<33;5;1M");
}

#[tokio::test]
async fn a_drag_report_without_a_gesture_is_ignored() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 2));
    harness.app.route_pointer(id, release(0, 0));

    harness.app.route_pointer(id, drag(0, 9));
    let outcome = harness.app.route_pointer(id, release(0, 9));

    assert_eq!(selected(&harness), Some("hello".to_string()));
    assert_eq!(outcome, ClipboardRequest::None);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn a_tab_opened_after_closing_one_starts_without_a_gesture() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    harness.app.route_pointer(id, press(0, 0, 1));

    close_active_tab(&mut harness);
    let (_second, _second_end) = opened_and_ready(&mut harness).await;

    assert_eq!(harness.app.drawer().active_pane().unwrap().gesture, crate::drawer::Gesture::Idle);
}

#[tokio::test]
async fn stepping_through_matches_after_output_scrolled_the_screen_continues_from_the_match() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "ab\r\nab\r\nab\r\n");
    open_search(&mut harness);
    type_query(&mut harness, "ab");
    harness.press(Message::TerminalSearchNext);

    for number in 0..40 {
        print(&harness, &format!("filler {number}\r\n"));
    }
    harness.press(Message::TerminalSearchNext);

    assert_eq!(selection_line(&harness), 2 - history_of(&harness) as i32);
}

fn history_of(harness: &Harness) -> usize {
    let tab = harness.app.drawer().active_pane().unwrap();
    tab.session.as_ref().unwrap().with_terminal(|terminal| terminal.history())
}

fn selection_line(harness: &Harness) -> i32 {
    let tab = harness.app.drawer().active_pane().unwrap();
    tab.session.as_ref().unwrap().with_terminal(|terminal| terminal.selection_match().unwrap().start.line)
}

#[tokio::test]
async fn typing_more_of_the_query_keeps_the_current_match() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "abc abd\r\nabd\r\n");
    open_search(&mut harness);
    type_query(&mut harness, "ab");
    harness.press(Message::TerminalSearchNext);
    harness.press(Message::TerminalSearchNext);
    assert_eq!(selection_line(&harness), 1);

    type_query(&mut harness, "abd");

    assert_eq!(selected(&harness), Some("abd".to_string()));
    assert_eq!(selection_line(&harness), 1);
}

#[tokio::test]
async fn the_search_buttons_hand_the_keys_back_to_the_input() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);

    assert!(harness.app.update(Message::TerminalSearchNext).units() > 0);
    assert!(harness.app.update(Message::TerminalSearchPrevious).units() > 0);
}

#[tokio::test]
async fn keys_the_search_input_did_not_take_never_reach_the_file_panes() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    harness.feed(Event::Listed {
        location: Location::Local,
        path: start.clone(),
        entries: vec![Entry { name: "a.txt".to_string(), path: start.join("a.txt"), ..Entry::default() }],
    });
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);
    harness.sent();

    press_key(&mut harness, Key::Named(Named::Delete), Modifiers::empty());
    press_key(&mut harness, Key::Named(Named::Enter), Modifiers::empty());
    press_key(&mut harness, Key::Named(Named::F5), Modifiers::empty());

    assert!(harness.app.modals.is_empty());
    assert!(harness.sent().is_empty());
    expect_silence(&mut end).await;
    assert!(harness.app.drawer().search().open);
}

#[tokio::test]
async fn escape_closes_a_modal_opened_over_the_search_bar_first() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    harness.feed(Event::Listed { location: Location::Local, path: start, entries: Vec::new() });
    let (_id, _end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);
    harness.press(Message::ActionRequested(crate::shortcuts::Action::NewFolder));
    assert!(!harness.app.modals.is_empty());
    assert!(harness.app.drawer().search().open);

    press_key(&mut harness, Key::Named(Named::Escape), Modifiers::empty());

    assert!(harness.app.modals.is_empty());
    assert!(harness.app.drawer().search().open);
}

#[tokio::test]
async fn the_chord_searches_again_by_refocusing_the_input() {
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    open_search(&mut harness);

    let task = ctrl_shift(&mut harness, "f");

    assert!(task.units() > 0);
    assert!(harness.app.drawer().search().open);
}

async fn exit_shell(harness: &mut Harness, id: u64) {
    harness.press(Message::TerminalEventReceived(id, TerminalEvent::Exited(Some(0))));
}

#[tokio::test]
async fn copy_and_page_chords_still_work_after_the_shell_exited() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    for number in 0..100 {
        print(&harness, &format!("row {number}\r\n"));
    }
    harness.app.route_pointer(id, press(0, 0, 2));
    exit_shell(&mut harness, id).await;

    let task = ctrl_shift(&mut harness, "c");
    press_key(&mut harness, Key::Named(Named::PageUp), Modifiers::SHIFT);

    assert!(task.units() > 0);
    assert!(offset(&harness) > 0);
}

#[tokio::test]
async fn ctrl_shift_v_after_the_shell_exited_does_nothing() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    exit_shell(&mut harness, id).await;

    assert_eq!(ctrl_shift(&mut harness, "v").units(), 0);
}

#[tokio::test]
async fn the_search_chord_opens_the_bar_after_the_shell_exited() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    exit_shell(&mut harness, id).await;

    let task = ctrl_shift(&mut harness, "f");

    assert!(harness.app.drawer().search().open);
    assert!(task.units() > 0);
}

fn tab_chord(harness: &mut Harness, key: Key) {
    press_key(harness, key, Modifiers::CTRL | Modifiers::SHIFT);
}

#[tokio::test]
async fn tab_chords_act_while_the_terminal_has_focus() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    tab_chord(&mut harness, Key::Named(Named::PageDown));
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, first);
    tab_chord(&mut harness, Key::Named(Named::PageUp));
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, second);
    tab_chord(&mut harness, Key::Character("w".into()));
    assert_eq!(tab_ids(&harness), vec![first]);
    tab_chord(&mut harness, Key::Character("t".into()));
    assert_eq!(requested_ids(&mut harness).len(), 1);
}

#[tokio::test]
async fn tab_chords_still_work_after_the_shell_exited() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);
    exit_shell(&mut harness, second).await;

    tab_chord(&mut harness, Key::Named(Named::PageDown));
    assert_eq!(harness.app.drawer().active_pane().unwrap().id, first);
    tab_chord(&mut harness, Key::Named(Named::PageUp));
    tab_chord(&mut harness, Key::Character("w".into()));
    assert_eq!(tab_ids(&harness), vec![first]);
}

#[tokio::test]
async fn tab_chords_do_nothing_with_a_modal_open() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _a) = open_remote(&mut harness, 3);
    let (_second, _b) = open_remote(&mut harness, 3);
    harness.app.modals.push(crate::modal::Modal::Info { title: "Notice".to_string(), body: "x".to_string() });

    tab_chord(&mut harness, Key::Character("w".into()));

    assert_eq!(harness.app.drawer().tabs.len(), 2);
}

#[tokio::test]
async fn ctrl_tab_reaches_the_shell() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    press_key(&mut harness, Key::Named(Named::Tab), Modifiers::CTRL);

    assert!(!read_bytes(&mut end, 1).await.is_empty());
}

fn report_directory(harness: &mut Harness, id: u64, host: &str, path: &str) {
    harness.press(Message::TerminalEventReceived(
        id,
        TerminalEvent::WorkingDirectory(porthmos_term::WorkingDirectory { host: host.into(), path: path.into() }),
    ));
}

fn tab_directory(harness: &Harness, id: u64) -> Option<String> {
    let pane = harness.app.drawer().pane(id).unwrap();
    pane.directory.directory().map(str::to_string)
}

fn navigations(harness: &mut Harness) -> Vec<(Location, String)> {
    harness
        .sent()
        .into_iter()
        .filter_map(|command| match command {
            Command::Navigate { location, to, .. } => Some((location, to.to_string_lossy().into_owned())),
            _ => None,
        })
        .collect()
}

fn run_action(harness: &mut Harness, action: crate::shortcuts::Action) {
    harness.press(Message::ActionRequested(action));
}

#[tokio::test]
async fn a_working_directory_event_updates_only_its_own_tab() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    report_directory(&mut harness, first, "web01", "/srv/app");

    assert_eq!(tab_directory(&harness, first), Some("/srv/app".to_string()));
    assert_eq!(tab_directory(&harness, second), None);
}

#[tokio::test]
async fn a_nested_ssh_host_clears_the_directory() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);
    report_directory(&mut harness, id, "web01", "/srv/app");

    report_directory(&mut harness, id, "db01", "/var/lib");

    assert_eq!(tab_directory(&harness, id), None);
}

#[tokio::test]
async fn open_directory_navigates_the_session_pane_for_a_remote_tab() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);
    report_directory(&mut harness, id, "web01", "/srv/app");
    harness.sent();

    run_action(&mut harness, crate::shortcuts::Action::TerminalOpenDirectory);

    assert_eq!(navigations(&mut harness), vec![(Location::Session(3), "/srv/app".to_string())]);
}

#[cfg(unix)]
#[tokio::test]
async fn open_directory_navigates_the_local_pane_for_a_local_tab() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(TerminalSource::Local);
    let id = harness.app.drawer().active_pane().unwrap().id;
    report_directory(&mut harness, id, "", "/tmp");
    harness.sent();

    run_action(&mut harness, crate::shortcuts::Action::TerminalOpenDirectory);

    assert_eq!(navigations(&mut harness), vec![(Location::Local, "/tmp".to_string())]);
}

#[tokio::test]
async fn open_directory_without_a_directory_does_nothing() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_id, _end) = open_remote(&mut harness, 3);
    harness.sent();

    run_action(&mut harness, crate::shortcuts::Action::TerminalOpenDirectory);

    assert!(navigations(&mut harness).is_empty());
}

#[tokio::test]
async fn open_directory_for_a_vanished_session_does_nothing() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);
    report_directory(&mut harness, id, "web01", "/srv/app");
    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });
    harness.sent();

    run_action(&mut harness, crate::shortcuts::Action::TerminalOpenDirectory);

    assert!(navigations(&mut harness).is_empty());
}

#[tokio::test]
async fn change_directory_types_a_quoted_cd_without_enter() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/my data/it's $HOME");
    let (id, mut end) = open_remote(&mut harness, 3);
    let start = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/my data/it's $HOME"));
    read_text(&mut end, start.len()).await;
    report_directory(&mut harness, id, "web01", "/srv/app");

    run_action(&mut harness, crate::shortcuts::Action::TerminalChangeDirectory);

    let typed = format!("cd -- {}", porthmos_ssh::shell_quote("/srv/my data/it's $HOME"));
    assert_eq!(read_text(&mut end, typed.len()).await, typed);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn change_directory_refuses_a_pane_path_with_control_characters() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/a\nb");
    let (id, mut end) = open_remote(&mut harness, 3);
    report_directory(&mut harness, id, "web01", "/srv/app");
    harness.app.notices();

    run_action(&mut harness, crate::shortcuts::Action::TerminalChangeDirectory);

    expect_silence(&mut end).await;
    assert!(harness.app.notices().iter().any(|notice| notice.severity == Severity::Warning));
}

#[tokio::test]
async fn change_directory_on_an_exited_tab_writes_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    report_directory(&mut harness, id, "web01", "/srv/app");
    exit_shell(&mut harness, id).await;

    run_action(&mut harness, crate::shortcuts::Action::TerminalChangeDirectory);

    expect_silence(&mut end).await;
}

fn ctrl_held(harness: &mut Harness, held: bool) {
    let modifiers = if held { Modifiers::CTRL } else { Modifiers::empty() };
    harness.press(Message::ModifiersChanged(modifiers));
}

fn osc8(target: &str, text: &str) -> String {
    format!("\x1b]8;;{target}\x1b\\{text}\x1b]8;;\x1b\\")
}

fn hover(row: u16, column: u16) -> PointerEvent {
    pointer(PointerKind::Move { dragging: false }, row, column, Side::Left, 0, 0)
}

fn last_job_url(harness: &mut Harness) -> Vec<(String, String)> {
    harness
        .launched()
        .into_iter()
        .map(|job| {
            let last = job.spec.args.last().map(|arg| arg.to_string_lossy().into_owned()).unwrap_or_default();
            (job.spec.program.to_string_lossy().into_owned(), last)
        })
        .collect()
}

#[tokio::test]
async fn ctrl_click_on_a_plain_url_opens_it_without_a_prompt() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "see https://example.org/x now");
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(id, press(0, 8, 1));

    assert_eq!(last_job_url(&mut harness), vec![("xdg-open".to_string(), "https://example.org/x".to_string())]);
    assert!(harness.app.modal().is_none());
    assert_eq!(selected(&harness), None);
}

#[tokio::test]
async fn ctrl_click_on_a_mismatched_osc8_link_asks_first_and_opens_nothing() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, &osc8("https://evil.example/login", "https://example.org"));
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(id, press(0, 3, 1));

    assert!(harness.launched().is_empty());
    assert!(matches!(
        harness.app.modal(),
        Some(crate::modal::Modal::OpenLink { target }) if target == "https://evil.example/login"
    ));
    assert!(harness.app.modal().unwrap().is_risky_to_accept());
    let _ = crate::view::root(&harness.app);
}

#[tokio::test]
async fn accepting_the_link_question_opens_the_target_once() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, &osc8("https://evil.example/login", "click here"));
    ctrl_held(&mut harness, true);
    harness.app.route_pointer(id, press(0, 3, 1));

    harness.press(Message::ModalAccepted);

    assert_eq!(last_job_url(&mut harness), vec![("xdg-open".to_string(), "https://evil.example/login".to_string())]);
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn declining_the_link_question_opens_nothing() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, &osc8("https://evil.example/login", "click here"));
    ctrl_held(&mut harness, true);
    harness.app.route_pointer(id, press(0, 3, 1));

    harness.press(Message::ModalDeclined);

    assert!(harness.launched().is_empty());
}

#[tokio::test]
async fn a_click_without_ctrl_selects_and_never_opens() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "https://example.org/x");

    harness.app.route_pointer(id, press(0, 3, 2));

    assert!(harness.launched().is_empty());
    assert!(selected(&harness).is_some());
}

#[tokio::test]
async fn ctrl_click_on_a_link_with_another_scheme_does_nothing() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, &osc8("file:///etc/passwd", "passwd"));
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(id, press(0, 2, 1));

    assert!(harness.launched().is_empty() && harness.app.modal().is_none());
}

#[tokio::test]
async fn a_program_that_asked_for_the_mouse_gets_the_ctrl_click_unless_shift_is_held() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1000h\x1b[?1006h https://example.org/x");
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(id, press(0, 8, 1));

    assert!(harness.launched().is_empty());
    assert!(!read_bytes(&mut end, 1).await.is_empty());

    harness.press(Message::ModifiersChanged(Modifiers::CTRL | Modifiers::SHIFT));
    harness.app.route_pointer(id, press(0, 8, 1));
    assert_eq!(last_job_url(&mut harness).len(), 1);
}

#[tokio::test]
async fn ctrl_hover_marks_the_link_and_releasing_ctrl_clears_it() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "https://example.org/x");

    harness.app.route_pointer(id, hover(0, 3));
    assert!(harness.app.drawer().active_pane().unwrap().hover.is_none());

    ctrl_held(&mut harness, true);
    harness.app.route_pointer(id, hover(0, 4));
    assert_eq!(harness.app.drawer().active_pane().unwrap().hover.as_ref().unwrap().target, "https://example.org/x");

    harness.app.route_pointer(id, hover(2, 4));
    assert!(harness.app.drawer().active_pane().unwrap().hover.is_none());

    harness.app.route_pointer(id, hover(0, 4));
    ctrl_held(&mut harness, false);
    assert!(harness.app.drawer().active_pane().unwrap().hover.is_none());
}

#[tokio::test]
async fn a_link_that_fails_to_open_pushes_an_error_notice() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "https://example.org/x");
    ctrl_held(&mut harness, true);
    harness.app.route_pointer(id, press(0, 3, 1));
    let token = harness.launched().first().expect("a launch").token;

    harness.finish_process(token, porthmos_core::edit::EditorExit::LaunchFailed("no opener".into()));

    let notice = harness.app.notices().last().expect("a notice");
    assert_eq!(notice.severity, Severity::Error);
}

#[tokio::test]
async fn hover_moves_are_not_reported_to_a_program_in_click_mode() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1000h\x1b[?1006h");

    harness.app.route_pointer(id, hover(0, 3));

    expect_silence(&mut end).await;
}

#[tokio::test]
async fn hover_moves_are_reported_to_a_program_that_asked_for_all_motion() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?1003h\x1b[?1006h");

    harness.app.route_pointer(id, hover(0, 3));

    assert!(!read_bytes(&mut end, 1).await.is_empty());
}

fn drop_on_drawer(harness: &mut Harness, paths: Vec<std::path::PathBuf>) {
    let frame = harness.app.frame();
    let top = crate::geometry::drawer_top(&frame, harness.app.drawer_px());
    let at = iced::Point::new(frame.workspace.x + 100.0, top + 10.0);
    harness.press(Message::Desktop(crate::native::DesktopEvent::Dropped { paths, at: Some(at) }));
    harness.press(Message::DesktopDropFlush);
}

fn dropped_files(names: &[&str]) -> (tempfile::TempDir, Vec<std::path::PathBuf>) {
    let root = tempfile::tempdir().unwrap();
    let paths = names
        .iter()
        .map(|name| {
            let path = root.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            path
        })
        .collect();
    (root, paths)
}

#[cfg(unix)]
#[tokio::test]
async fn a_drop_on_a_local_terminal_reaches_the_shell() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(TerminalSource::Local);
    let (_keep, paths) = dropped_files(&["unmistakable.txt"]);

    drop_on_drawer(&mut harness, paths);

    let tab = harness.app.drawer().active_pane().unwrap();
    for _ in 0..100 {
        let snapshot = tab.snapshot().unwrap();
        let screen: String = (0..snapshot.size.rows).map(|row| snapshot.row_text(row)).collect();
        if screen.contains("unmistakable.txt") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the dropped path never reached the shell");
}

#[tokio::test]
async fn a_drop_over_a_remote_terminal_is_refused_with_a_notice_and_never_reaches_the_panes() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    let (_keep, paths) = dropped_files(&["a.txt"]);
    harness.sent();

    drop_on_drawer(&mut harness, paths);

    expect_silence(&mut end).await;
    assert!(harness.sent().iter().all(|command| !matches!(command, Command::Copy { .. })));
    assert_eq!(harness.app.notices().last().unwrap().severity, Severity::Warning);
}

#[cfg(unix)]
#[tokio::test]
async fn a_dropped_path_with_control_characters_is_refused() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(TerminalSource::Local);
    let paths = vec![std::path::PathBuf::from("/tmp/bad\nname")];

    drop_on_drawer(&mut harness, paths);

    assert_eq!(harness.app.notices().last().unwrap().severity, Severity::Warning);
    let snapshot = harness.app.drawer().active_pane().unwrap().snapshot().unwrap();
    let screen: String = (0..snapshot.size.rows).map(|row| snapshot.row_text(row)).collect();
    assert!(!screen.contains("bad"), "{screen:?}");
}

#[tokio::test]
async fn a_drop_outside_the_drawer_still_goes_to_the_panes() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;
    let (_keep, paths) = dropped_files(&["a.txt"]);
    let at = iced::Point::new(100.0, 10.0);

    harness.press(Message::Desktop(crate::native::DesktopEvent::Dropped { paths, at: Some(at) }));
    harness.press(Message::DesktopDropFlush);

    expect_silence(&mut end).await;
    assert!(harness.app.notices().iter().all(|notice| notice.severity != Severity::Warning));
}

#[tokio::test]
async fn a_drop_on_an_exited_terminal_writes_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    exit_shell(&mut harness, id).await;
    let (_keep, paths) = dropped_files(&["a.txt"]);

    drop_on_drawer(&mut harness, paths);

    expect_silence(&mut end).await;
}

fn paste_text(harness: &mut Harness, id: u64, text: &str) {
    harness.press(Message::TerminalPasted(id, Some(text.to_string())));
}

#[tokio::test]
async fn a_single_line_paste_goes_straight_to_the_shell() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    paste_text(&mut harness, id, "ls -la");

    assert_eq!(read_text(&mut end, 6).await, "ls -la");
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn a_multi_line_paste_without_bracketed_mode_asks_first_and_writes_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    paste_text(&mut harness, id, "rm -rf x\nls\n");

    assert!(matches!(harness.app.modal(), Some(crate::modal::Modal::ConfirmPaste { terminal, .. }) if *terminal == id));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn a_multi_line_paste_in_bracketed_mode_goes_straight_to_the_shell() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    print(&harness, "\x1b[?2004h");

    paste_text(&mut harness, id, "a\nb");

    assert_eq!(read_text(&mut end, 6 + 3 + 6).await, "\x1b[200~a\nb\x1b[201~");
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn accepting_the_paste_question_writes_the_text_to_the_same_tab() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    paste_text(&mut harness, id, "a\nb");

    harness.press(Message::ModalAccepted);

    assert_eq!(read_text(&mut end, 3).await, "a\rb");
    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn enter_accepts_and_escape_cancels_the_paste_question() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    paste_text(&mut harness, id, "a\nb");
    press_key(&mut harness, Key::Named(Named::Escape), Modifiers::empty());
    assert!(harness.app.modal().is_none());
    expect_silence(&mut end).await;

    paste_text(&mut harness, id, "c\nd");
    press_key(&mut harness, Key::Named(Named::Enter), Modifiers::empty());
    assert_eq!(read_text(&mut end, 3).await, "c\rd");
}

#[tokio::test]
async fn declining_the_paste_question_writes_nothing() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    paste_text(&mut harness, id, "a\nb");

    harness.press(Message::ModalDeclined);

    expect_silence(&mut end).await;
}

#[tokio::test]
async fn closing_the_tab_before_accepting_discards_the_paste() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (_second, mut second_end) = open_remote(&mut harness, 3);
    harness.press(Message::TerminalTabSelected(first));
    paste_text(&mut harness, first, "a\nb");

    harness.press(Message::TerminalTabClosed(first));
    harness.press(Message::ModalAccepted);

    let start = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/data"));
    read_text(&mut second_end, start.len()).await;
    expect_silence(&mut second_end).await;
}

#[tokio::test]
async fn an_exited_tab_discards_the_paste() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;
    paste_text(&mut harness, id, "a\nb");
    exit_shell(&mut harness, id).await;

    harness.press(Message::ModalAccepted);

    expect_silence(&mut end).await;
}

#[tokio::test]
async fn hovering_after_a_selection_started_does_not_extend_it() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "hello world");
    harness.app.route_pointer(id, press(0, 0, 1));
    harness.app.route_pointer(id, drag(0, 4));
    let before = selected(&harness);

    harness.app.route_pointer(id, hover(0, 9));

    assert_eq!(selected(&harness), before);
}

#[tokio::test]
async fn switching_tab_mid_drag_ends_the_gesture_of_the_tab_left() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (_second, _b) = open_remote(&mut harness, 3);
    harness.press(Message::TerminalTabSelected(first));
    harness.app.route_pointer(first, press(0, 0, 1));
    assert_ne!(harness.app.drawer().active_pane().unwrap().gesture, crate::drawer::Gesture::Idle);

    tab_chord(&mut harness, Key::Named(Named::PageDown));

    let left = harness.app.drawer().pane(first).unwrap();
    assert_eq!(left.gesture, crate::drawer::Gesture::Idle);
}

#[tokio::test]
async fn ctrl_double_click_opens_the_link_once() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    print(&harness, "https://example.org/x");
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(id, press(0, 3, 1));
    harness.app.route_pointer(id, release(0, 3));
    harness.app.route_pointer(id, press(0, 3, 2));
    harness.app.route_pointer(id, release(0, 3));
    harness.app.route_pointer(id, press(0, 3, 3));

    assert_eq!(last_job_url(&mut harness).len(), 1);
}

#[tokio::test]
async fn stepping_tabs_from_the_palette_reveals_and_focuses_the_drawer() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _a) = open_remote(&mut harness, 3);
    let (_second, _b) = open_remote(&mut harness, 3);
    harness.app.toggle_terminal();
    assert!(!harness.app.drawer().open);

    run_action(&mut harness, crate::shortcuts::Action::TerminalNextTab);

    assert!(harness.app.drawer().open && harness.app.drawer().focused);
}

#[tokio::test]
async fn tab_chords_work_while_the_search_bar_is_open() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (_second, _b) = open_remote(&mut harness, 3);
    open_search(&mut harness);

    tab_chord(&mut harness, Key::Named(Named::PageDown));

    assert_eq!(harness.app.drawer().active_pane().unwrap().id, first);
}

#[tokio::test]
async fn paste_ctrl_o_style_controls_ask_before_reaching_the_shell() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    paste_text(&mut harness, id, "rm -rf ~\u{f}");

    assert!(matches!(harness.app.modal(), Some(crate::modal::Modal::ConfirmPaste { .. })));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn new_tab_follows_the_active_tab_not_the_focused_pane() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_id, _end) = open_remote(&mut harness, 3);

    assert!(harness.app.terminal_new_tab_possible());
    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });
    assert!(!harness.app.terminal_new_tab_possible());
}

#[tokio::test]
async fn change_directory_needs_a_directory_the_terminal_reported() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);
    assert!(!harness.app.terminal_directory_changeable());

    report_directory(&mut harness, id, "web01", "/srv/app");
    assert!(harness.app.terminal_directory_changeable());

    report_directory(&mut harness, id, "db01", "/var/lib");
    assert!(!harness.app.terminal_directory_changeable());
}

#[tokio::test]
async fn opening_a_terminal_creates_one_pane_and_one_tab_with_the_same_id() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");

    let (id, _end) = open_remote(&mut harness, 3);

    let drawer = harness.app.drawer();
    assert_eq!((drawer.panes.len(), drawer.tabs.len()), (1, 1));
    assert_eq!((drawer.tabs[0].id, drawer.panes[0].id), (id, id));
    drawer.assert_consistent();
}

#[tokio::test]
async fn closing_a_tab_removes_its_pane() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (id, _end) = open_remote(&mut harness, 3);

    harness.press(Message::TerminalTabClosed(id));

    assert!(harness.app.drawer().panes.is_empty());
    harness.app.drawer().assert_consistent();
}

fn open_split(harness: &mut Harness, direction: Direction) -> (u64, ShellEnd) {
    harness.app.split_terminal(direction);
    let id = requested_id(harness);
    let (stream, end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: Handover::new(stream) });
    (id, end)
}

fn side(first: Layout, second: Layout) -> Layout {
    Layout::Split { direction: Direction::Right, first: Box::new(first), second: Box::new(second) }
}

fn stacked(first: Layout, second: Layout) -> Layout {
    Layout::Split { direction: Direction::Down, first: Box::new(first), second: Box::new(second) }
}

#[tokio::test]
async fn splitting_asks_for_a_shell_of_the_same_session() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _end) = open_remote(&mut harness, 3);
    harness.app.toggle_terminal();
    harness.app.toggle_terminal();

    harness.app.split_terminal(Direction::Right);

    let sent: Vec<Command> =
        harness.sent().into_iter().filter(|command| matches!(command, Command::OpenTerminal { .. })).collect();
    assert!(matches!(sent.as_slice(), [Command::OpenTerminal { session: 3, .. }]), "{sent:?}");
    let wanted = &harness.app.drawer().wanted;
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].placement, Placement::Split { tab: first, target: first, direction: Direction::Right });
    assert_eq!(harness.app.drawer().panes.len(), 1);
    assert!(harness.app.drawer().open && harness.app.drawer().focused);
}

#[tokio::test]
async fn a_split_pane_joins_the_layout_second_and_takes_focus() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);

    let (second, _b) = open_split(&mut harness, Direction::Right);

    let drawer = harness.app.drawer();
    assert_eq!(drawer.tabs.len(), 1);
    assert_eq!(drawer.tabs[0].id, first);
    assert_eq!(drawer.tabs[0].layout, side(Layout::Leaf(first), Layout::Leaf(second)));
    assert_eq!(drawer.tabs[0].focus, second);
    drawer.assert_consistent();
}

#[tokio::test]
async fn splitting_the_new_pane_nests_the_layout() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (a, _a) = open_remote(&mut harness, 3);
    let (b, _b) = open_split(&mut harness, Direction::Right);

    let (c, _c) = open_split(&mut harness, Direction::Down);

    let layout = &harness.app.drawer().tabs[0].layout;
    assert_eq!(*layout, side(Layout::Leaf(a), stacked(Layout::Leaf(b), Layout::Leaf(c))));
    harness.app.drawer().assert_consistent();
}

#[tokio::test]
async fn two_pending_splits_of_one_pane_both_land() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (a, _a) = open_remote(&mut harness, 3);
    harness.app.split_terminal(Direction::Right);
    harness.app.split_terminal(Direction::Down);
    let ids: Vec<u64> = requested_ids(&mut harness).into_iter().map(|(id, _)| id).collect();
    let (first_stream, _x) = shell_pipe();
    let (second_stream, _y) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: ids[1], session: 3, stream: Handover::new(second_stream) });
    harness.feed(Event::TerminalOpened { id: ids[0], session: 3, stream: Handover::new(first_stream) });

    let drawer = harness.app.drawer();
    let mut leaves = drawer.tabs[0].layout.leaves();
    leaves.sort_unstable();
    assert_eq!(leaves, vec![a, ids[0], ids[1]]);
    assert_eq!(drawer.tabs[0].id, a);
    drawer.assert_consistent();
}

#[tokio::test]
async fn a_split_whose_tab_was_closed_never_appears_and_closes_its_stream() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    harness.app.split_terminal(Direction::Right);
    let pending = requested_id(&mut harness);
    harness.press(Message::TerminalTabClosed(first));
    let (stream, mut late) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });

    assert!(harness.app.drawer().panes.is_empty() && harness.app.drawer().tabs.is_empty());
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), late.from_client.read_to_end(&mut rest)).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_split_whose_target_pane_is_missing_drops_the_stream() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    harness.app.drawer.wanted.push(Wanted {
        id: 900,
        source: TerminalSource::Remote(3),
        directory: Some(VfsPath::new("/srv/data")),
        placement: Placement::Split { tab: first, target: 777, direction: Direction::Right },
    });
    let (stream, mut late) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: 900, session: 3, stream: Handover::new(stream) });

    assert_eq!(harness.app.drawer().panes.len(), 1);
    assert!(harness.app.drawer().wanted.is_empty());
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), late.from_client.read_to_end(&mut rest)).await.unwrap().unwrap();
    harness.app.drawer().assert_consistent();
}

#[tokio::test]
async fn splitting_without_a_terminal_does_nothing() {
    let mut harness = Harness::new();

    harness.app.split_terminal(Direction::Right);

    assert!(harness.sent().iter().all(|command| !matches!(command, Command::OpenTerminal { .. })));
    assert!(harness.app.notices().is_empty());
    assert!(harness.app.drawer().wanted.is_empty());
}

#[tokio::test]
async fn splitting_after_the_session_disconnected_warns() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (_first, _end) = open_remote(&mut harness, 3);
    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });
    harness.app.notices();

    harness.app.split_terminal(Direction::Down);

    assert!(harness.app.notices().iter().any(|notice| notice.severity == Severity::Warning));
    assert!(harness.app.drawer().wanted.is_empty());
}

#[tokio::test]
async fn a_failed_split_leaves_the_layout_alone() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    harness.app.split_terminal(Direction::Right);
    let pending = requested_id(&mut harness);

    harness.feed(Event::TerminalOpenFailed { id: pending, message: "refused".into() });

    let drawer = harness.app.drawer();
    assert_eq!(drawer.tabs[0].layout, Layout::Leaf(first));
    assert_eq!(drawer.tabs[0].focus, first);
    assert!(drawer.wanted.is_empty());
    assert!(harness.app.notices().iter().any(|notice| notice.severity == Severity::Error));
}

#[tokio::test]
async fn a_split_pane_keeps_the_background_tab_active_if_the_user_switched() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);
    harness.press(Message::TerminalTabSelected(first));
    harness.app.split_terminal(Direction::Right);
    let pending = requested_id(&mut harness);
    harness.press(Message::TerminalTabSelected(second));
    let (stream, _end) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });

    let drawer = harness.app.drawer();
    assert_eq!(drawer.active_tab().unwrap().id, second);
    assert_eq!(drawer.tabs[0].layout, side(Layout::Leaf(first), Layout::Leaf(pending)));
    assert_eq!(drawer.tabs[0].focus, pending);
    drawer.assert_consistent();
}

#[cfg(unix)]
#[tokio::test]
async fn a_split_of_a_local_terminal_starts_immediately() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(TerminalSource::Local);
    harness.sent();

    harness.app.split_terminal(Direction::Down);

    assert_eq!(harness.app.drawer().tabs[0].layout.leaves().len(), 2);
    assert!(harness.sent().iter().all(|command| !matches!(command, Command::OpenTerminal { .. })));
    harness.app.drawer().assert_consistent();
}

async fn two_panes(harness: &mut Harness) -> (u64, ShellEnd, u64, ShellEnd) {
    let (first, first_end) = opened_and_ready(harness).await;
    let (second, mut second_end) = open_split(harness, Direction::Right);
    let cd = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv/data"));
    read_text(&mut second_end, cd.len()).await;
    (first, first_end, second, second_end)
}

fn print_to(harness: &Harness, id: u64, text: &str) {
    let pane = harness.app.drawer().pane(id).unwrap();
    pane.session.as_ref().unwrap().with_terminal(|terminal| terminal.feed(text.as_bytes()));
}

fn focused_pane(harness: &Harness) -> u64 {
    harness.app.drawer().active_tab().unwrap().focus
}

fn type_character(harness: &mut Harness, character: &str) {
    press_key(harness, Key::Character(character.into()), Modifiers::empty());
}

#[tokio::test]
async fn focusing_toward_a_neighbour_moves_the_focus() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    assert_eq!(focused_pane(&harness), second);

    harness.app.focus_pane_toward(Toward::Left);
    assert_eq!(focused_pane(&harness), first);

    harness.app.focus_pane_toward(Toward::Left);
    assert_eq!(focused_pane(&harness), first);
    harness.app.focus_pane_toward(Toward::Right);
    assert_eq!(focused_pane(&harness), second);
    assert!(harness.app.drawer().focused);
}

#[tokio::test]
async fn focusing_clears_the_gesture_and_search_of_the_pane_left() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    print_to(&harness, second, "hello world");
    open_search(&mut harness);
    harness.app.route_pointer(second, press(0, 0, 1));
    assert_ne!(harness.app.drawer().pane(second).unwrap().gesture, crate::drawer::Gesture::Idle);

    harness.app.focus_pane(first);

    let left = harness.app.drawer().pane(second).unwrap();
    assert!(!left.search.open);
    assert_eq!(left.gesture, crate::drawer::Gesture::Idle);
    assert_eq!(focused_pane(&harness), first);
}

#[tokio::test]
async fn typed_keys_reach_only_the_focused_pane() {
    let mut harness = Harness::new();
    let (_first, mut first_end, second, mut second_end) = two_panes(&mut harness).await;
    assert_eq!(focused_pane(&harness), second);

    type_character(&mut harness, "x");

    assert_eq!(read_text(&mut second_end, 1).await, "x");
    expect_silence(&mut first_end).await;

    harness.app.focus_pane_toward(Toward::Left);
    type_character(&mut harness, "y");

    assert_eq!(read_text(&mut first_end, 1).await, "y");
    expect_silence(&mut second_end).await;
}

#[tokio::test]
async fn a_paste_is_written_only_to_the_pane_it_was_requested_for() {
    let mut harness = Harness::new();
    let (first, mut first_end, _second, mut second_end) = two_panes(&mut harness).await;

    harness.app.terminal_pasted(first, Some("hi".to_string()));

    assert_eq!(read_text(&mut first_end, 2).await, "hi");
    expect_silence(&mut second_end).await;
}

#[tokio::test]
async fn a_press_on_an_unfocused_pane_only_focuses_it() {
    let mut harness = Harness::new();
    let (first, mut first_end, second, mut second_end) = two_panes(&mut harness).await;
    print_to(&harness, first, "\x1b[?1000h\x1b[?1006hhello world");

    harness.app.route_pointer(first, press(0, 0, 1));
    harness.app.route_pointer(first, drag(0, 4));
    harness.app.route_pointer(first, release(0, 4));

    assert_eq!(focused_pane(&harness), first);
    assert_eq!(harness.app.drawer().pane(first).unwrap().gesture, crate::drawer::Gesture::Idle);
    assert_ne!(focused_pane(&harness), second);
    expect_silence(&mut first_end).await;
    expect_silence(&mut second_end).await;
    let selection = harness.app.drawer().pane(first).unwrap();
    assert_eq!(selection.session.as_ref().unwrap().with_terminal(|terminal| terminal.selected_text()), None);
}

#[tokio::test]
async fn a_press_on_the_focused_pane_still_starts_a_selection() {
    let mut harness = Harness::new();
    let (_first, _a, second, _b) = two_panes(&mut harness).await;
    print_to(&harness, second, "hello world");

    harness.app.route_pointer(second, press(0, 0, 1));

    assert!(matches!(harness.app.drawer().pane(second).unwrap().gesture, crate::drawer::Gesture::Selecting { .. }));
}

#[tokio::test]
async fn a_wheel_over_an_unfocused_pane_reaches_that_pane_without_moving_focus() {
    let mut harness = Harness::new();
    let (first, mut first_end, second, mut second_end) = two_panes(&mut harness).await;
    print_to(&harness, first, "\x1b[?1000h\x1b[?1006h");

    harness.app.route_pointer(first, wheel(1));

    assert!(read_bytes(&mut first_end, 10).await.starts_with(b"\x1b[<64;"));
    expect_silence(&mut second_end).await;
    assert_eq!(focused_pane(&harness), second);
}

#[tokio::test]
async fn hover_updates_the_link_of_the_pane_under_the_pointer() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    print_to(&harness, first, "see https://example.org/x");
    ctrl_held(&mut harness, true);

    harness.app.route_pointer(first, hover(0, 6));

    assert!(harness.app.drawer().pane(first).unwrap().hover.is_some());
    assert!(harness.app.drawer().pane(second).unwrap().hover.is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn a_drop_over_the_drawer_goes_to_the_focused_pane_only() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(TerminalSource::Local);
    harness.app.split_terminal(Direction::Down);
    let tab = harness.app.drawer().active_tab().unwrap();
    let (first, second) = (tab.layout.leaves()[0], tab.focus);
    let (_keep, paths) = dropped_files(&["unmistakable.txt"]);

    drop_on_drawer(&mut harness, paths);

    let on_screen = |id: u64| {
        let snapshot = harness.app.drawer().pane(id).unwrap().snapshot().unwrap();
        (0..snapshot.size.rows).map(|row| snapshot.row_text(row)).collect::<String>().contains("unmistakable.txt")
    };
    for _ in 0..100 {
        if on_screen(second) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(on_screen(second));
    assert!(!on_screen(first));
}

#[tokio::test]
async fn a_press_on_an_unfocused_pane_of_an_unfocused_drawer_focuses_both() {
    let mut harness = Harness::new();
    let (first, _a, _second, _b) = two_panes(&mut harness).await;
    chord(&mut harness);
    assert!(!harness.app.drawer().focused);

    harness.app.route_pointer(first, press(0, 0, 1));

    assert!(harness.app.drawer().focused);
    assert_eq!(focused_pane(&harness), first);
}

async fn three_panes(harness: &mut Harness) -> (u64, ShellEnd, u64, ShellEnd, u64, ShellEnd) {
    let (a, a_end, b, b_end) = two_panes(harness).await;
    let (c, c_end) = open_split(harness, Direction::Down);
    (a, a_end, b, b_end, c, c_end)
}

async fn reads_end_of_file(end: &mut ShellEnd) {
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), end.from_client.read_to_end(&mut rest)).await.unwrap().unwrap();
}

#[tokio::test]
async fn closing_the_focused_pane_gives_its_space_to_the_sibling() {
    let mut harness = Harness::new();
    let (a, _a, b, _b, c, _c) = three_panes(&mut harness).await;
    harness.app.focus_pane(b);

    harness.app.close_terminal_pane(b);

    let tab = &harness.app.drawer().tabs[0];
    assert_eq!(tab.layout, side(Layout::Leaf(a), Layout::Leaf(c)));
    assert_eq!(tab.focus, c);
    harness.app.drawer().assert_consistent();
}

#[tokio::test]
async fn closing_an_unfocused_pane_keeps_the_focus() {
    let mut harness = Harness::new();
    let (a, _a, _b, _b2, c, _c) = three_panes(&mut harness).await;
    harness.app.focus_pane(a);

    harness.app.close_terminal_pane(c);

    assert_eq!(focused_pane(&harness), a);
    assert_eq!(harness.app.drawer().panes.len(), 2);
    harness.app.drawer().assert_consistent();
}

#[tokio::test]
async fn closing_the_last_pane_of_a_tab_closes_the_tab() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);

    harness.app.close_terminal_pane(second);

    let drawer = harness.app.drawer();
    assert_eq!(drawer.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), vec![first]);
    assert_eq!(drawer.panes.len(), 1);
    assert!(drawer.open);
    drawer.assert_consistent();
}

#[tokio::test]
async fn closing_the_last_pane_of_the_last_tab_closes_the_drawer() {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;

    harness.app.close_terminal_pane(id);

    let drawer = harness.app.drawer();
    assert!(drawer.tabs.is_empty() && drawer.panes.is_empty() && !drawer.open && !drawer.focused);
}

#[tokio::test]
async fn closing_the_focused_pane_through_the_helper_acts_on_the_focus() {
    let mut harness = Harness::new();
    let (a, _a, b, _b) = two_panes(&mut harness).await;

    harness.app.close_focused_pane();

    assert_eq!(harness.app.drawer().tabs[0].layout, Layout::Leaf(a));
    assert!(harness.app.drawer().pane(b).is_none());
}

#[tokio::test]
async fn closing_a_pane_closes_its_shell_channel() {
    let mut harness = Harness::new();
    let (_a, mut a_end, b, mut b_end) = two_panes(&mut harness).await;

    harness.app.close_terminal_pane(b);

    reads_end_of_file(&mut b_end).await;
    expect_silence(&mut a_end).await;
}

#[tokio::test]
async fn closing_a_tab_closes_every_pane_channel() {
    let mut harness = Harness::new();
    let (a, mut a_end, _b, mut b_end) = two_panes(&mut harness).await;

    harness.press(Message::TerminalTabClosed(a));

    reads_end_of_file(&mut a_end).await;
    reads_end_of_file(&mut b_end).await;
    assert!(harness.app.drawer().panes.is_empty());
}

#[tokio::test]
async fn closing_a_pane_drops_the_splits_pending_for_it() {
    let mut harness = Harness::new();
    let (_a, _a_end, b, _b_end) = two_panes(&mut harness).await;
    harness.app.split_terminal(Direction::Down);
    let pending = requested_id(&mut harness);
    harness.app.close_terminal_pane(b);
    let (stream, mut late) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });

    assert_eq!(harness.app.drawer().panes.len(), 1);
    assert!(harness.app.drawer().wanted.is_empty());
    reads_end_of_file(&mut late).await;
}

#[tokio::test]
async fn a_paste_confirmation_pending_for_a_closed_pane_writes_nothing() {
    let mut harness = Harness::new();
    let (_a, mut a_end, b, _b_end) = two_panes(&mut harness).await;
    harness.app.terminal_pasted(b, Some("one\ntwo".to_string()));
    assert!(matches!(harness.app.modal(), Some(crate::modal::Modal::ConfirmPaste { .. })));
    harness.app.close_terminal_pane(b);

    harness.press(Message::ModalAccepted);

    expect_silence(&mut a_end).await;
}

#[tokio::test]
async fn a_session_ending_ends_the_panes_of_every_tab_including_background_ones() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    connect(&mut harness, 4, "beta", "/srv/other");
    let (a, _a) = open_remote(&mut harness, 3);
    let (b, _b) = open_split(&mut harness, Direction::Right);
    harness.app.split_terminal(Direction::Down);
    let _pending = requested_id(&mut harness);
    let (c, _c) = open_remote(&mut harness, 4);

    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });

    let drawer = harness.app.drawer();
    let exited: Vec<(u64, bool)> = drawer.panes.iter().map(|pane| (pane.id, pane.exited.is_some())).collect();
    assert_eq!(exited, vec![(a, true), (b, true), (c, false)]);
    assert!(drawer.wanted.is_empty());
    assert_eq!(drawer.tabs.len(), 2);
    drawer.assert_consistent();
}

#[tokio::test]
async fn an_exited_pane_stays_until_closed() {
    let mut harness = Harness::new();
    let (a, _a, b, _b) = two_panes(&mut harness).await;

    exit_shell(&mut harness, b).await;

    assert_eq!(harness.app.drawer().panes.len(), 2);
    assert!(harness.app.drawer().pane(b).unwrap().exited.is_some());
    harness.app.close_terminal_pane(b);
    assert_eq!(harness.app.drawer().tabs[0].layout, Layout::Leaf(a));
}

#[tokio::test]
async fn random_sequences_of_operations_keep_the_drawer_consistent() {
    for seed in [1u64, 7, 42] {
        let mut harness = Harness::new();
        connect(&mut harness, 3, "alpha", "/srv/data");
        connect(&mut harness, 4, "beta", "/srv/other");
        let mut ends = Vec::new();
        let mut state = seed;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        let (_first, end) = open_remote(&mut harness, 3);
        ends.push(end);
        for _ in 0..150 {
            let direction = if next() % 2 == 0 { Direction::Right } else { Direction::Down };
            match next() % 8 {
                0 | 1 => harness.app.split_terminal(direction),
                2 => harness.app.close_focused_pane(),
                3 => {
                    let ids: Vec<u64> = harness.app.drawer().panes.iter().map(|pane| pane.id).collect();
                    if !ids.is_empty() {
                        harness.app.close_terminal_pane(ids[next() % ids.len()]);
                    }
                }
                4 => {
                    let ids: Vec<u64> = harness.app.drawer().tabs.iter().map(|tab| tab.id).collect();
                    if !ids.is_empty() {
                        harness.press(Message::TerminalTabSelected(ids[next() % ids.len()]));
                    }
                }
                5 => harness.app.open_embedded_terminal(TerminalSource::Remote(3 + (next() % 2) as u64)),
                6 => harness.app.focus_pane_toward([Toward::Left, Toward::Right, Toward::Up, Toward::Down][next() % 4]),
                _ => {
                    harness.feed(Event::Disconnected { session: 4, name: "beta".to_string() });
                    connect(&mut harness, 4, "beta", "/srv/other");
                }
            }
            for (id, session) in requested_ids(&mut harness) {
                let (stream, end) = shell_pipe();
                ends.push(end);
                harness.feed(Event::TerminalOpened { id, session, stream: Handover::new(stream) });
            }
            harness.app.drawer().assert_consistent();
        }
    }
}

#[tokio::test]
async fn the_split_chords_split_and_the_focus_chords_move() {
    let mut harness = Harness::new();
    let (first, _a) = opened_and_ready(&mut harness).await;

    tab_chord(&mut harness, Key::Character("d".into()));
    let pending = requested_id(&mut harness);
    let (stream, _b) = shell_pipe();
    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });
    assert_eq!(harness.app.drawer().tabs[0].layout, side(Layout::Leaf(first), Layout::Leaf(pending)));

    tab_chord(&mut harness, Key::Named(Named::ArrowLeft));
    assert_eq!(focused_pane(&harness), first);
    tab_chord(&mut harness, Key::Named(Named::ArrowRight));
    assert_eq!(focused_pane(&harness), pending);

    tab_chord(&mut harness, Key::Character("w".into()));
    assert_eq!(harness.app.drawer().tabs[0].layout, Layout::Leaf(first));
}

#[tokio::test]
async fn layout_chords_never_reach_the_shell() {
    let mut harness = Harness::new();
    let (_a, mut first_end, _b, mut second_end) = two_panes(&mut harness).await;

    for key in [
        Key::Named(Named::ArrowLeft),
        Key::Named(Named::ArrowRight),
        Key::Named(Named::ArrowUp),
        Key::Named(Named::ArrowDown),
        Key::Character("d".into()),
    ] {
        tab_chord(&mut harness, key);
    }

    expect_silence(&mut first_end).await;
    expect_silence(&mut second_end).await;
}

#[tokio::test]
async fn layout_chords_work_while_the_search_bar_is_open_and_in_an_exited_pane() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    open_search(&mut harness);

    tab_chord(&mut harness, Key::Named(Named::ArrowLeft));
    assert_eq!(focused_pane(&harness), first);

    exit_shell(&mut harness, first).await;
    tab_chord(&mut harness, Key::Named(Named::ArrowRight));
    assert_eq!(focused_pane(&harness), second);
    tab_chord(&mut harness, Key::Named(Named::ArrowLeft));
    assert_eq!(focused_pane(&harness), first);
    tab_chord(&mut harness, Key::Character("w".into()));
    assert!(harness.app.drawer().pane(first).is_none());
}

#[tokio::test]
async fn layout_chords_do_nothing_with_a_modal_open() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    harness.app.modals.push(crate::modal::Modal::Info { title: "Notice".to_string(), body: "x".to_string() });

    tab_chord(&mut harness, Key::Named(Named::ArrowLeft));
    tab_chord(&mut harness, Key::Character("w".into()));

    assert_eq!(focused_pane(&harness), second);
    assert!(harness.app.drawer().pane(first).is_some());
}

#[tokio::test]
async fn the_close_pane_action_and_the_close_tab_action_differ() {
    let mut harness = Harness::new();
    let (a, _a, _b, _b2) = two_panes(&mut harness).await;

    run_action(&mut harness, crate::shortcuts::Action::TerminalClosePane);
    assert_eq!(harness.app.drawer().tabs[0].layout, Layout::Leaf(a));

    let (_c, _c_end) = open_split(&mut harness, Direction::Right);
    run_action(&mut harness, crate::shortcuts::Action::TerminalCloseTab);
    assert!(harness.app.drawer().tabs.is_empty());
}

#[tokio::test]
async fn the_split_and_focus_actions_work_from_the_palette_path() {
    let mut harness = Harness::new();
    let (first, _a) = opened_and_ready(&mut harness).await;

    run_action(&mut harness, crate::shortcuts::Action::TerminalSplitDown);
    let pending = requested_id(&mut harness);
    let (stream, _b) = shell_pipe();
    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });
    run_action(&mut harness, crate::shortcuts::Action::TerminalFocusUp);

    assert_eq!(harness.app.drawer().tabs[0].layout, stacked(Layout::Leaf(first), Layout::Leaf(pending)));
    assert_eq!(focused_pane(&harness), first);
}

#[tokio::test]
async fn a_press_on_an_ended_unfocused_pane_still_focuses_it() {
    let mut harness = Harness::new();
    let (first, _a, second, _b) = two_panes(&mut harness).await;
    assert_eq!(focused_pane(&harness), second);
    harness.feed(Event::Disconnected { session: 3, name: "alpha".to_string() });
    assert!(harness.app.drawer().pane(first).unwrap().session.is_none());

    harness.app.route_pointer(first, press(0, 0, 1));

    assert_eq!(focused_pane(&harness), first);
}

#[tokio::test]
async fn the_click_that_focused_a_pane_does_not_count_towards_a_double_click() {
    let mut harness = Harness::new();
    let (first, _a, _second, _b) = two_panes(&mut harness).await;
    print_to(&harness, first, "hello world");

    harness.app.route_pointer(first, press(0, 0, 1));
    harness.app.route_pointer(first, release(0, 0));
    harness.app.route_pointer(first, press(0, 0, 2));

    assert!(matches!(
        harness.app.drawer().pane(first).unwrap().gesture,
        crate::drawer::Gesture::Selecting { clicks: 1, .. }
    ));
    harness.app.route_pointer(first, release(0, 0));
    harness.app.route_pointer(first, press(0, 0, 3));
    assert!(matches!(
        harness.app.drawer().pane(first).unwrap().gesture,
        crate::drawer::Gesture::Selecting { clicks: 2, .. }
    ));
    harness.app.route_pointer(first, release(0, 0));
    harness.app.route_pointer(first, press(0, 0, 1));
    assert!(matches!(
        harness.app.drawer().pane(first).unwrap().gesture,
        crate::drawer::Gesture::Selecting { clicks: 1, .. }
    ));
}

#[tokio::test]
async fn a_split_arriving_closes_the_search_bar_of_the_pane_it_takes_focus_from() {
    let mut harness = Harness::new();
    let (first, _a) = opened_and_ready(&mut harness).await;
    harness.app.split_terminal(Direction::Right);
    let pending = requested_id(&mut harness);
    open_search(&mut harness);
    assert!(harness.app.drawer().pane(first).unwrap().search.open);
    let (stream, _b) = shell_pipe();

    harness.feed(Event::TerminalOpened { id: pending, session: 3, stream: Handover::new(stream) });

    assert_eq!(focused_pane(&harness), pending);
    assert!(!harness.app.drawer().pane(first).unwrap().search.open);
}

async fn ended_terminal_beside_two_local_files() -> Harness {
    let mut harness = Harness::new();
    let (id, _end) = opened_and_ready(&mut harness).await;
    let path = harness.start_folder();
    let entries = ["a", "b"].into_iter().map(|name| Entry {
        name: name.to_string(),
        path: path.join(name),
        ..Default::default()
    });
    let entries = entries.collect();
    harness.feed(Event::Listed { location: Location::Local, path, entries });
    exit_shell(&mut harness, id).await;
    harness.sent();
    harness
}

#[tokio::test]
async fn file_keys_do_nothing_while_an_ended_terminal_has_the_keyboard() {
    let mut harness = ended_terminal_beside_two_local_files().await;
    let before = harness.app.local().panel.cursor();

    for key in [Named::ArrowDown, Named::Enter, Named::Backspace, Named::Delete, Named::F7] {
        press_key(&mut harness, Key::Named(key), Modifiers::empty());
    }

    assert_eq!(harness.app.local().panel.cursor(), before);
    assert!(harness.app.modal().is_none());
    assert!(harness.sent().is_empty());
    let notice = harness.app.notices().last().expect("a notice").message.to_string();
    assert_eq!(notice, porthmos_core::i18n::text("gui.terminal.ended_keys"));
}

#[tokio::test]
async fn clicking_a_file_gives_the_keyboard_back_after_a_terminal_ended() {
    let mut harness = ended_terminal_beside_two_local_files().await;

    harness.press(Message::RowPressed(crate::app::PanelSide::Local, 0));
    harness.press(Message::MouseReleased);
    press_key(&mut harness, Key::Named(Named::ArrowDown), Modifiers::empty());

    assert!(!harness.app.drawer().focused);
    assert_eq!(harness.app.local().panel.cursor(), 1);
}

#[tokio::test]
async fn the_panel_toggles_are_not_sent_to_the_shell() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    let _ = ctrl_shift(&mut harness, "a");
    let _ = ctrl_shift(&mut harness, "j");

    assert!(harness.app.agent_open());
    assert!(!harness.app.drawer().open);
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn a_new_transfer_never_takes_over_a_focused_terminal() {
    use porthmos_core::transfer::rows::{QueueRow, RowKind, RowState};
    let mut harness = Harness::new();
    let (_id, _end) = opened_and_ready(&mut harness).await;
    let row = QueueRow {
        kind: RowKind::Single(1),
        label: "file".to_string(),
        direction: porthmos_core::transfer::Direction::Upload,
        files_done: 0,
        files_total: 1,
        bytes_done: 0,
        bytes_total: 10,
        state: RowState::Running,
        paused: false,
        session_id: Some(1),
        failure: None,
    };

    harness.feed(Event::TransfersChanged(porthmos_core::transfer::TransferSnapshot {
        rows: vec![row],
        ..porthmos_core::transfer::TransferSnapshot::default()
    }));

    assert_eq!(harness.app.bottom_view(), Some(DrawerView::Terminals));
    assert!(harness.app.drawer().focused);
}

#[tokio::test]
async fn tab_chords_leave_an_exited_terminal_alone_while_connections_is_shown() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha", "/srv/data");
    let (first, _a) = open_remote(&mut harness, 3);
    let (second, _b) = open_remote(&mut harness, 3);
    exit_shell(&mut harness, second).await;
    harness.press(Message::ManagerToggled);

    tab_chord(&mut harness, Key::Character("w".into()));

    assert_eq!(tab_ids(&harness), vec![first, second]);
}

fn labelled(harness: &mut Harness, environment: Option<&str>, color: Option<&str>) {
    let entry = porthmos_core::profiles::ConnectionEntry {
        name: "alpha".to_string(),
        protocol: "sftp".to_string(),
        host: "alpha.example.com".to_string(),
        port: 22,
        username: "me".to_string(),
        password: None,
        options: Default::default(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        environment: environment.map(str::to_string),
        local_model_only: false,
        color: color.map(str::to_string),
        source: porthmos_core::profiles::ConnectionSource::Profile,
        policy: Default::default(),
    };
    harness.feed(Event::Profiles(vec![entry]));
}

#[tokio::test]
async fn a_server_is_marked_only_when_it_is_production_or_has_a_colour() {
    for (environment, color, marked) in
        [(None, None, false), (Some("staging"), None, false), (Some("prod"), None, true), (None, Some("blue"), true)]
    {
        let mut harness = Harness::new();
        labelled(&mut harness, environment, color);
        opened_and_ready(&mut harness).await;

        let mark = harness.app.server_mark(TerminalSource::Remote(3));

        assert_eq!(mark.is_some(), marked, "{environment:?} {color:?}");
        assert_eq!(harness.app.server_mark(TerminalSource::Local), None);
    }
}

#[tokio::test]
async fn a_destructive_paste_on_production_asks_even_in_bracketed_mode_and_enter_cancels() {
    let mut harness = Harness::new();
    labelled(&mut harness, Some("prod"), None);
    let (id, mut end) = opened_and_ready(&mut harness).await;
    let session = harness.app.drawer().pane(id).and_then(|pane| pane.session.clone()).unwrap();
    end.to_client.write_all(b"\x1b[?2004h").await.unwrap();
    while !session.with_terminal(|terminal| terminal.modes().bracketed_paste) {
        tokio::task::yield_now().await;
    }

    paste_text(&mut harness, id, "rm -rf /var/lib/app\n");
    assert!(matches!(
        harness.app.modal(),
        Some(crate::modal::Modal::ConfirmPaste { production: Some((server, _)), .. }) if server == "alpha"
    ));
    press_key(&mut harness, Key::Named(Named::Enter), Modifiers::empty());

    assert!(harness.app.modal().is_none());
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn harmless_pastes_and_pastes_off_production_are_not_held_back() {
    for (environment, text) in [(Some("prod"), "ls\npwd\n"), (Some("prod"), "rm -rf x"), (Some("dev"), "rm -rf x\n")] {
        let mut harness = Harness::new();
        labelled(&mut harness, environment, None);
        let (id, _end) = opened_and_ready(&mut harness).await;

        paste_text(&mut harness, id, text);

        assert!(
            !matches!(harness.app.modal(), Some(crate::modal::Modal::ConfirmPaste { production: Some(_), .. })),
            "{environment:?} {text:?}"
        );
    }
}

#[tokio::test]
async fn only_the_remote_pane_of_a_production_server_warns_before_deleting() {
    for (environment, side, warned) in [
        (Some("prod"), PanelSide::Remote, true),
        (Some("prod"), PanelSide::Local, false),
        (Some("staging"), PanelSide::Remote, false),
    ] {
        let mut harness = Harness::new();
        labelled(&mut harness, environment, None);
        opened_and_ready(&mut harness).await;

        assert_eq!(harness.app.production_server(side).is_some(), warned, "{environment:?} {side:?}");
    }
}

#[tokio::test]
async fn composed_text_reaches_the_focused_terminal_only() {
    let mut harness = Harness::new();
    let (id, mut end) = opened_and_ready(&mut harness).await;

    harness.press(Message::TerminalComposed(id + 1, "no".to_string()));
    harness.press(Message::TerminalComposed(id, "日本".to_string()));

    assert_eq!(read_text(&mut end, "日本".len()).await, "日本");
    chord(&mut harness);
    harness.press(Message::TerminalComposed(id, "no".to_string()));
    expect_silence(&mut end).await;
}

#[tokio::test]
async fn a_focused_terminal_keeps_ctrl_k_and_ctrl_j_for_the_shell() {
    let mut harness = Harness::new();
    let (_id, mut end) = opened_and_ready(&mut harness).await;

    press_key(&mut harness, Key::Character("k".into()), Modifiers::CTRL);
    press_key(&mut harness, Key::Character("j".into()), Modifiers::CTRL);

    assert_eq!(read_bytes(&mut end, 2).await, [0x0b, 0x0a]);
    assert!(harness.app.drawer().open);
    assert!(harness.app.tool().is_none());
}

#[tokio::test]
async fn the_panel_header_names_the_server_of_the_shown_terminal() {
    let mut harness = Harness::new();
    let _opened = opened_and_ready(&mut harness).await;

    let mark = crate::view::drawer::header_connection(&harness.app).expect("a connection label");
    assert_eq!(mark.name, "alpha");

    harness.press(Message::HistoryViewSelected);
    assert!(crate::view::drawer::header_connection(&harness.app).is_none());
}

#[tokio::test]
async fn dragging_the_edge_resizes_the_drawer_until_the_button_is_released() {
    let mut harness = Harness::new();
    harness.app.toggle_terminal();
    let before = harness.app.drawer_px();

    harness.press(Message::ResizeStarted(crate::app::Resize::Drawer));
    harness.press(Message::CursorMoved(iced::Point::new(300.0, 300.0)));
    let dragged = harness.app.drawer_px();
    harness.press(Message::MouseReleased);
    harness.press(Message::CursorMoved(iced::Point::new(300.0, 500.0)));

    assert!(dragged > before);
    assert_eq!(harness.app.drawer_px(), dragged);
}

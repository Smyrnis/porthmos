use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_core::{
    Command, ConnectionState, Event, Handover, Location, Severity, Snippet, SnippetOutcome, SnippetResult, VfsPath,
};
use tokio::io::AsyncReadExt;

use crate::app::Message;
use crate::drawer::DrawerView;
use crate::modal::Modal;
use crate::shortcuts::Action;
use crate::snippet_form::DraftChange;
use crate::snippets_view::{RunPhase, TargetMode};
use crate::testing::{Harness, shell_pipe};
use crate::workspace::Workspace;

fn saved(name: &str, protocol: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        name: name.to_string(),
        protocol: protocol.to_string(),
        host: "h".to_string(),
        port: 22,
        username: "u".to_string(),
        password: None,
        options: Default::default(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

fn snippet(name: &str, command: &str) -> Snippet {
    Snippet {
        name: name.to_string(),
        folder: String::new(),
        tags: Vec::new(),
        description: String::new(),
        command: command.to_string(),
        defaults: Default::default(),
    }
}

fn ready(snippets: Vec<Snippet>) -> Harness {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![saved("alpha", "sftp"), saved("beta", "sftp"), saved("files", "ftp")]));
    harness.feed(Event::Snippets(snippets));
    harness.sent();
    harness
}

fn state(harness: &mut Harness, name: &str, state: ConnectionState) {
    harness.feed(Event::ConnectionState { name: name.to_string(), state });
}

fn connect(harness: &mut Harness, session: u64, name: &str) {
    state(harness, name, ConnectionState::Connected);
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: true });
    harness.feed(Event::Listed {
        location: Location::Session(session),
        path: VfsPath::new("/srv"),
        entries: Vec::new(),
    });
}

fn runs(sent: &[Command]) -> Vec<(u64, String, Vec<String>)> {
    sent.iter()
        .filter_map(|command| match command {
            Command::RunSnippet { run, command, connections } => Some((*run, command.clone(), connections.clone())),
            _ => None,
        })
        .collect()
}

fn finished(status: u32) -> SnippetOutcome {
    SnippetOutcome::Finished(SnippetResult {
        status: Some(status),
        stdout: "out".to_string(),
        stderr: String::new(),
        stdout_hidden: 0,
        stderr_hidden: 0,
        elapsed: std::time::Duration::from_secs(1),
    })
}

#[tokio::test]
async fn the_snippets_action_opens_the_view_without_a_terminal() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::ShowSnippets));

    assert_eq!(harness.app.workspace(), Workspace::Snippets);
    assert!(!harness.app.terminal_has_keys());
    let _ = crate::view::root(&harness.app);
}

#[tokio::test]
async fn an_arriving_list_fills_the_state() {
    let harness = ready(vec![snippet("disk", "df -h"), snippet("up", "uptime")]);

    assert_eq!(harness.app.snippets().rows.len(), 2);
}

#[tokio::test]
async fn new_snippet_opens_a_blank_form_and_submit_saves_it() {
    let mut harness = ready(vec![]);

    harness.press(Message::ActionRequested(Action::NewSnippet));
    assert!(matches!(harness.app.modal(), Some(Modal::Snippet { .. })));
    harness.press(Message::SnippetDraftChanged(DraftChange::Name("disk".to_string())));
    harness.press(Message::SnippetDraftChanged(DraftChange::Command("df -h {{path}}".to_string())));
    harness.press(Message::ModalAccepted);

    assert!(harness.app.modal().is_none());
    let sent = harness.sent();
    let [Command::SaveSnippet { original: None, snippet }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!((snippet.name.as_str(), snippet.command.as_str()), ("disk", "df -h {{path}}"));
}

#[tokio::test]
async fn an_invalid_draft_keeps_the_form_open_with_the_reason_and_sends_nothing() {
    let mut harness = ready(vec![]);
    harness.press(Message::SnippetFormRequested(None));

    harness.press(Message::ModalAccepted);

    let Some(Modal::Snippet { problem, .. }) = harness.app.modal() else {
        panic!("the form should stay open");
    };
    assert!(problem.is_some());
    assert!(harness.sent().is_empty());
    harness.press(Message::SnippetDraftChanged(DraftChange::Name("x".to_string())));
    let Some(Modal::Snippet { problem, .. }) = harness.app.modal() else {
        panic!("the form should stay open");
    };
    assert!(problem.is_none());
}

#[tokio::test]
async fn editing_a_snippet_saves_under_its_original_name() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);

    harness.press(Message::SnippetFormRequested(Some("disk".to_string())));
    harness.press(Message::SnippetDraftChanged(DraftChange::Name("space".to_string())));
    harness.press(Message::ModalAccepted);

    let sent = harness.sent();
    let [Command::SaveSnippet { original: Some(original), snippet }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!((original.as_str(), snippet.name.as_str()), ("disk", "space"));
}

#[tokio::test]
async fn editing_an_unknown_snippet_opens_nothing() {
    let mut harness = ready(vec![]);

    harness.press(Message::SnippetFormRequested(Some("ghost".to_string())));

    assert!(harness.app.modal().is_none());
}

#[tokio::test]
async fn deleting_asks_first_and_the_safe_choice_is_the_default() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);

    harness.press(Message::SnippetDeleteRequested("disk".to_string()));
    assert!(harness.sent().is_empty());
    harness.press(Message::ModalDeclined);
    assert!(harness.sent().is_empty());
    harness.press(Message::SnippetDeleteRequested("disk".to_string()));
    harness.press(Message::ModalAccepted);

    assert!(matches!(harness.sent().as_slice(), [Command::DeleteSnippet { name }] if name == "disk"));
}

#[tokio::test]
async fn running_without_any_saved_connection_says_so() {
    let mut harness = Harness::new();
    harness.feed(Event::Snippets(vec![snippet("disk", "df -h")]));

    harness.press(Message::SnippetRunRequested("disk".to_string()));

    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Warning));
}

#[tokio::test]
async fn the_run_dialog_defaults_to_the_connected_ones_and_runs_them() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.sent();

    harness.press(Message::SnippetRunRequested("disk".to_string()));
    let Some(Modal::SnippetRun(dialog)) = harness.app.modal() else {
        panic!("the run dialog should open");
    };
    assert_eq!(dialog.chosen(), ["alpha"]);
    harness.press(Message::ModalAccepted);

    assert!(harness.app.modal().is_none());
    assert_eq!(runs(&harness.sent()), vec![(1, "df -h".to_string(), vec!["alpha".to_string()])]);
    assert_eq!(harness.app.workspace(), Workspace::Snippets);
    let run = harness.app.snippets().run.as_ref().expect("a run view");
    assert_eq!(run.rows.len(), 1);
}

#[tokio::test]
async fn run_is_refused_until_the_variables_are_filled_and_the_value_is_quoted() {
    let mut harness = ready(vec![snippet("list", "ls {{dir}}")]);
    connect(&mut harness, 3, "alpha");
    harness.sent();
    harness.press(Message::SnippetRunRequested("list".to_string()));

    harness.press(Message::ModalAccepted);
    assert!(matches!(harness.app.modal(), Some(Modal::SnippetRun(_))));
    assert!(harness.sent().is_empty());
    harness.press(Message::SnippetValueChanged("dir".to_string(), "/a b; rm -rf /".to_string()));
    harness.press(Message::ModalAccepted);

    let sent = runs(&harness.sent());
    assert_eq!(sent[0].1, "ls '/a b; rm -rf /'");
}

#[tokio::test]
async fn choosing_all_includes_unconnected_connections_and_the_ones_that_cannot_run() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.sent();
    harness.press(Message::SnippetRunRequested("disk".to_string()));

    harness.press(Message::SnippetTargetModeChanged(TargetMode::All));
    harness.press(Message::ModalAccepted);

    let sent = runs(&harness.sent());
    assert_eq!(sent[0].2, ["alpha", "beta", "files"]);
}

#[tokio::test]
async fn hand_picking_toggles_single_connections_and_none_blocks_run() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    harness.press(Message::SnippetRunRequested("disk".to_string()));
    harness.press(Message::SnippetTargetModeChanged(TargetMode::Chosen));

    harness.press(Message::ModalAccepted);
    assert!(harness.sent().is_empty(), "nothing is chosen yet");
    harness.press(Message::SnippetTargetToggled("beta".to_string()));
    harness.press(Message::ModalAccepted);

    assert_eq!(runs(&harness.sent())[0].2, ["beta"]);
}

#[tokio::test]
async fn the_next_run_of_the_same_snippet_starts_from_the_last_choice() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    harness.press(Message::SnippetRunRequested("disk".to_string()));
    harness.press(Message::SnippetTargetModeChanged(TargetMode::Chosen));
    harness.press(Message::SnippetTargetToggled("beta".to_string()));
    harness.press(Message::ModalAccepted);
    harness.sent();

    harness.press(Message::SnippetRunRequested("disk".to_string()));

    let Some(Modal::SnippetRun(dialog)) = harness.app.modal() else {
        panic!("the run dialog should open");
    };
    assert_eq!(dialog.chosen(), ["beta"]);
}

#[tokio::test]
async fn outcomes_update_the_rows_and_cancel_goes_to_the_core() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.press(Message::SnippetRunRequested("disk".to_string()));
    harness.press(Message::ModalAccepted);
    harness.sent();

    harness.feed(Event::SnippetRan { run: 1, connection: "alpha".to_string(), outcome: SnippetOutcome::Started });
    harness.press(Message::SnippetRunCancelled(Some("alpha".to_string())));
    harness.press(Message::SnippetRunCancelled(None));
    harness.feed(Event::SnippetRan { run: 1, connection: "alpha".to_string(), outcome: finished(0) });

    let sent = harness.sent();
    assert!(matches!(&sent[0], Command::CancelSnippetRun { run: 1, connection: Some(name) } if name == "alpha"));
    assert!(matches!(&sent[1], Command::CancelSnippetRun { run: 1, connection: None }));
    let run = harness.app.snippets().run.as_ref().unwrap();
    assert!(matches!(run.rows[0].phase, RunPhase::Done(_)));
    assert!(run.finished());
}

#[tokio::test]
async fn outcomes_of_a_replaced_run_are_ignored() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    for _ in 0..2 {
        harness.press(Message::SnippetRunRequested("disk".to_string()));
        harness.press(Message::ModalAccepted);
    }

    harness.feed(Event::SnippetRan { run: 1, connection: "alpha".to_string(), outcome: finished(0) });

    let run = harness.app.snippets().run.as_ref().unwrap();
    assert_eq!(run.run, 2);
    assert!(!matches!(run.rows[0].phase, RunPhase::Done(_)));
}

#[tokio::test]
async fn row_toggle_and_copy_all_work_and_the_view_builds_with_every_phase() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.press(Message::SnippetRunRequested("disk".to_string()));
    harness.press(Message::SnippetTargetModeChanged(TargetMode::All));
    harness.press(Message::ModalAccepted);
    harness.feed(Event::SnippetRan { run: 1, connection: "alpha".to_string(), outcome: finished(2) });
    harness.feed(Event::SnippetRan { run: 1, connection: "beta".to_string(), outcome: SnippetOutcome::TimedOut });
    harness.feed(Event::SnippetRan {
        run: 1,
        connection: "files".to_string(),
        outcome: SnippetOutcome::Unsupported(porthmos_core::Message::new("no")),
    });

    assert!(harness.app.snippets().run.as_ref().unwrap().rows[0].expanded);
    harness.press(Message::SnippetRowToggled("alpha".to_string()));
    let _ = harness.app.update(Message::SnippetCopyAll);

    assert!(!harness.app.snippets().run.as_ref().unwrap().rows[0].expanded);
    let _ = crate::view::root(&harness.app);
}

#[tokio::test]
async fn send_to_terminal_types_the_command_without_a_newline_after_the_terminal_opens() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.sent();
    harness.press(Message::SnippetRunRequested("disk".to_string()));

    harness.press(Message::SnippetSendRequested);

    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.drawer().view, DrawerView::Terminals);
    let sent = harness.sent();
    assert!(runs(&sent).is_empty());
    let id = sent
        .iter()
        .find_map(|command| match command {
            Command::OpenTerminal { id, .. } => Some(*id),
            _ => None,
        })
        .expect("an OpenTerminal command");
    let (stream, mut end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: Handover::new(stream) });
    let expected = format!("cd -- {} && clear\rdf -h", porthmos_ssh::shell_quote("/srv"));
    let mut bytes = vec![0u8; expected.len()];
    tokio::time::timeout(std::time::Duration::from_secs(2), end.from_client.read_exact(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), expected);
    let mut more = [0u8; 1];
    let waited = tokio::time::timeout(std::time::Duration::from_millis(150), end.from_client.read(&mut more)).await;
    assert!(waited.is_err(), "no newline may follow");
}

#[tokio::test]
async fn send_to_terminal_is_refused_for_a_command_with_control_characters() {
    let mut harness = ready(vec![snippet("two", "echo a\necho b")]);
    connect(&mut harness, 3, "alpha");
    harness.sent();
    harness.press(Message::SnippetRunRequested("two".to_string()));

    harness.press(Message::SnippetSendRequested);

    assert!(harness.sent().is_empty());
    assert_eq!(harness.app.notices().last().map(|notice| notice.severity), Some(Severity::Warning));
}

#[tokio::test]
async fn send_to_terminal_writes_straight_into_an_open_terminal_of_that_connection() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Remote(3));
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
    let cd = format!("cd -- {} && clear\r", porthmos_ssh::shell_quote("/srv"));
    let mut bytes = vec![0u8; cd.len()];
    end.from_client.read_exact(&mut bytes).await.unwrap();
    harness.press(Message::TransfersViewSelected);
    harness.press(Message::SnippetRunRequested("disk".to_string()));

    harness.press(Message::SnippetSendRequested);

    let mut typed = vec![0u8; 5];
    tokio::time::timeout(std::time::Duration::from_secs(2), end.from_client.read_exact(&mut typed))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(typed, b"df -h");
    assert_eq!(harness.app.drawer().view, DrawerView::Terminals);
    assert!(harness.sent().iter().all(|command| !matches!(command, Command::OpenTerminal { .. })));
}

#[tokio::test]
async fn running_a_snippet_in_the_terminal_keeps_the_snippets_view() {
    let mut harness = ready(vec![snippet("disk", "df -h")]);
    connect(&mut harness, 3, "alpha");
    harness.press(Message::ActionRequested(Action::ShowSnippets));
    harness.press(Message::SnippetRunRequested("disk".to_string()));

    harness.press(Message::SnippetSendRequested);

    assert_eq!(harness.app.workspace(), Workspace::Snippets);
    assert_eq!(harness.app.bottom_view(), Some(DrawerView::Terminals));
    assert!(harness.app.drawer().focused);
}

#[test]
fn the_bottom_panel_has_two_fixed_tabs_after_the_terminals() {
    let harness = Harness::new();

    assert_eq!(crate::view::drawer::strip_labels(&harness.app), ["Transfers", "History"]);
}

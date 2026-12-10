use std::{collections::BTreeSet, time::Duration};

use porthmos_core::{Message, Snippet, SnippetOutcome, SnippetResult};

use super::{Blocked, DIFF_LINES, LineMark, RunDialog, RunPhase, RunSummary, RunView, SnippetsState, TargetChoice};
use super::{TargetInfo, TargetMode, diff_lines};

fn snippet(name: &str, folder: &str, command: &str, tags: &[&str]) -> Snippet {
    Snippet {
        name: name.to_string(),
        folder: folder.to_string(),
        command: command.to_string(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        ..Snippet::default()
    }
}

fn state(rows: Vec<Snippet>) -> SnippetsState {
    let mut state = SnippetsState::default();
    state.apply_list(rows);
    state
}

fn names(rows: Vec<&Snippet>) -> Vec<&str> {
    rows.into_iter().map(|row| row.name.as_str()).collect()
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn result(status: Option<u32>, stdout: &str, stderr: &str) -> SnippetResult {
    SnippetResult {
        status,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        stdout_hidden: 0,
        stderr_hidden: 0,
        elapsed: Duration::from_millis(400),
    }
}

fn view(names: &[&str]) -> RunView {
    RunView::new(1, "df", "df -h", &list(names))
}

#[test]
fn search_narrows_by_name_folder_tag_and_command_ignoring_case() {
    let mut state = state(vec![
        snippet("Disk", "ops", "df -h", &["space"]),
        snippet("nginx", "web", "journalctl -u nginx", &["logs"]),
        snippet("memory", "", "free -m", &[]),
    ]);

    for (search, expected) in [
        ("disk", vec!["Disk"]),
        ("WEB", vec!["nginx"]),
        ("LOGS", vec!["nginx"]),
        ("free", vec!["memory"]),
        ("  ", vec!["Disk", "nginx", "memory"]),
        ("zzz", vec![]),
    ] {
        state.search = search.to_string();
        assert_eq!(names(state.visible()), expected, "{search}");
    }
}

#[test]
fn search_finds_greek_text_including_a_word_ending_sigma() {
    let mut state = state(vec![snippet("ΟΔΟΣ", "", "ls", &[]), snippet("other", "", "ls", &[])]);

    state.search = "οδος".to_string();

    assert_eq!(names(state.visible()), ["ΟΔΟΣ"]);
}

#[test]
fn folders_are_alphabetical_with_the_folderless_group_last() {
    let state = state(vec![
        snippet("z", "", "x", &[]),
        snippet("b", "web", "x", &[]),
        snippet("a", "web", "x", &[]),
        snippet("c", "Ops", "x", &[]),
    ]);

    let grouped: Vec<(String, Vec<&str>)> =
        state.grouped().into_iter().map(|(folder, members)| (folder, names(members))).collect();

    assert_eq!(
        grouped,
        [("Ops".to_string(), vec!["c"]), ("web".to_string(), vec!["a", "b"]), (String::new(), vec!["z"])]
    );
}

#[test]
fn a_new_list_keeps_the_selection_only_while_it_still_exists() {
    let mut state = state(vec![snippet("a", "", "x", &[]), snippet("b", "", "x", &[])]);
    state.selected = Some("b".to_string());

    state.apply_list(vec![snippet("a", "", "x", &[]), snippet("b", "", "y", &[])]);
    assert_eq!(state.selected.as_deref(), Some("b"));
    state.apply_list(vec![snippet("a", "", "x", &[])]);
    assert_eq!(state.selected, None);
}

#[test]
fn a_snippet_never_run_defaults_to_the_connected_connections() {
    let mut state = SnippetsState::default();
    assert_eq!(state.choice_for("df"), TargetChoice::Connected);

    state.last_targets.insert("df".to_string(), TargetChoice::All);
    assert_eq!(state.choice_for("df"), TargetChoice::All);
}

#[test]
fn all_connected_and_chosen_resolve_in_saved_order() {
    let saved = list(&["a", "b", "c", "d"]);
    let connected = set(&["d", "b", "ghost"]);

    assert_eq!(TargetChoice::All.resolve(&saved, &connected), saved);
    assert_eq!(TargetChoice::Connected.resolve(&saved, &connected), list(&["b", "d"]));
    assert_eq!(TargetChoice::Chosen(set(&["c", "a", "deleted"])).resolve(&saved, &connected), list(&["a", "c"]));
    assert!(TargetChoice::Connected.resolve(&saved, &BTreeSet::new()).is_empty());
}

#[test]
fn ticking_a_connection_turns_the_current_selection_into_a_chosen_one() {
    let saved = list(&["a", "b", "c"]);
    let connected = set(&["a", "b"]);

    let unticked = TargetChoice::Connected.toggled("a", &saved, &connected);
    assert_eq!(unticked, TargetChoice::Chosen(set(&["b"])));
    let ticked = unticked.toggled("c", &saved, &connected);
    assert_eq!(ticked, TargetChoice::Chosen(set(&["b", "c"])));
    assert_eq!(TargetChoice::All.toggled("b", &saved, &connected), TargetChoice::Chosen(set(&["a", "c"])));
}

#[test]
fn outcomes_move_each_row_through_its_phases() {
    let mut view = view(&["a", "b"]);
    assert!(view.rows.iter().all(|row| row.phase == RunPhase::Waiting));

    view.apply_outcome(1, "a", SnippetOutcome::Connecting);
    assert_eq!(view.rows[0].phase, RunPhase::Connecting);
    view.apply_outcome(1, "a", SnippetOutcome::Started);
    assert_eq!(view.rows[0].phase, RunPhase::Running);
    view.apply_outcome(1, "a", SnippetOutcome::Finished(result(Some(0), "out", "")));
    assert_eq!(view.rows[0].phase, RunPhase::Done(result(Some(0), "out", "")));
    assert_eq!(view.rows[1].phase, RunPhase::Waiting);
}

#[test]
fn a_late_outcome_for_another_run_or_an_unknown_connection_is_ignored() {
    let mut view = view(&["a"]);

    view.apply_outcome(2, "a", SnippetOutcome::Started);
    view.apply_outcome(1, "ghost", SnippetOutcome::Started);

    assert_eq!(view.rows[0].phase, RunPhase::Waiting);
    assert_eq!(view.rows.len(), 1);
}

#[test]
fn the_state_forwards_outcomes_to_the_current_run_and_ignores_them_without_one() {
    let mut state = SnippetsState::default();
    state.apply_outcome(1, "a", SnippetOutcome::Started);
    assert!(state.run.is_none());

    state.start_run(view(&["a"]));
    state.apply_outcome(1, "a", SnippetOutcome::Started);

    assert_eq!(state.run.as_ref().unwrap().rows[0].phase, RunPhase::Running);
}

#[test]
fn the_summary_counts_every_kind_of_end() {
    let mut view = view(&["ok", "bad", "late", "out", "down", "lost", "ftp", "stop", "broke", "busy", "wait"]);
    let outcomes = [
        ("ok", SnippetOutcome::Finished(result(Some(0), "", ""))),
        ("bad", SnippetOutcome::Finished(result(Some(2), "", ""))),
        ("late", SnippetOutcome::Finished(result(None, "", ""))),
        ("out", SnippetOutcome::TimedOut),
        ("down", SnippetOutcome::ConnectFailed(Message::new("no route"))),
        ("lost", SnippetOutcome::ConnectionLost),
        ("ftp", SnippetOutcome::Unsupported(Message::new("can't run commands"))),
        ("stop", SnippetOutcome::Cancelled),
        ("broke", SnippetOutcome::Failed(Message::new("channel refused"))),
        ("busy", SnippetOutcome::Started),
    ];
    for (name, outcome) in outcomes {
        view.apply_outcome(1, name, outcome);
    }

    assert_eq!(view.summary(), RunSummary { ok: 1, failed: 6, skipped: 2, running: 2 });
    assert!(!view.finished());
}

#[test]
fn a_run_is_finished_when_nothing_is_waiting_connecting_or_running() {
    let mut view = view(&["a", "b"]);
    view.apply_outcome(1, "a", SnippetOutcome::Cancelled);
    assert!(!view.finished());

    view.apply_outcome(1, "b", SnippetOutcome::TimedOut);

    assert!(view.finished());
}

#[test]
fn a_row_expands_and_collapses() {
    let mut view = view(&["a", "b"]);

    view.toggle("b");
    assert!(!view.rows[0].expanded && view.rows[1].expanded);
    view.toggle("b");
    view.toggle("ghost");

    assert!(view.rows.iter().all(|row| !row.expanded));
}

#[test]
fn copy_all_labels_each_connection_and_keeps_run_order() {
    let mut view = view(&["one", "two", "three"]);
    view.apply_outcome(1, "one", SnippetOutcome::Finished(result(Some(0), "alpha\n", "")));
    view.apply_outcome(1, "two", SnippetOutcome::Finished(result(Some(1), "partial", "boom")));
    view.apply_outcome(1, "three", SnippetOutcome::ConnectFailed(Message::new("no route")));

    assert_eq!(
        view.copy_all(),
        "== one (exit 0) ==\nalpha\n\n== two (exit 1) ==\npartial\nboom\n\n== three (no route) ==\n"
    );
}

#[test]
fn phase_texts_name_what_happened() {
    assert_eq!(RunPhase::TimedOut.status_text(), "timed out");
    assert_eq!(RunPhase::Cancelled.status_text(), "cancelled");
    assert_eq!(RunPhase::ConnectionLost.status_text(), "connection lost");
    assert_eq!(RunPhase::Connecting.status_text(), "connecting");
    assert_eq!(RunPhase::Done(result(None, "", "")).status_text(), "ended without an exit status");
    assert!(RunPhase::Running.is_running() && !RunPhase::TimedOut.is_running());
}

fn target(name: &str, connected: bool, runs_commands: bool) -> TargetInfo {
    TargetInfo { name: name.to_string(), connected, runs_commands }
}

fn dialog(command: &str, choice: TargetChoice) -> RunDialog {
    let targets =
        vec![target("a", true, true), target("b", false, true), target("c", false, true), target("ftp", true, false)];
    RunDialog::new(snippet("s", "", command, &[]), choice, targets)
}

#[test]
fn the_dialog_counts_what_will_connect_and_what_cannot_run() {
    let all = dialog("df", TargetChoice::All);

    assert_eq!(all.chosen(), ["a", "b", "c", "ftp"]);
    assert_eq!(all.connect_count(), 2);
    assert_eq!(all.unsupported_count(), 1);
    let connected = dialog("df", TargetChoice::Connected);
    assert_eq!(connected.chosen(), ["a", "ftp"]);
    assert_eq!(connected.connect_count(), 0);
}

#[test]
fn switching_the_mode_keeps_what_was_chosen_when_it_becomes_a_hand_picked_set() {
    let mut dialog = dialog("df", TargetChoice::Connected);

    dialog.set_mode(TargetMode::Chosen);
    assert_eq!(dialog.choice, TargetChoice::Chosen(set(&["a", "ftp"])));
    dialog.toggle("b");
    dialog.toggle("ftp");
    assert_eq!(dialog.chosen(), ["a", "b"]);
    dialog.set_mode(TargetMode::All);
    assert_eq!(dialog.chosen().len(), 4);
    assert_eq!(dialog.choice.mode(), TargetMode::All);
}

#[test]
fn run_is_blocked_with_the_reason_until_it_makes_sense() {
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&[]))).blocked(), Some(Blocked::NoTarget));
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&["ftp"]))).blocked(), Some(Blocked::NothingCanRun));
    assert_eq!(dialog("df", TargetChoice::All).blocked(), None);
    let mut with_variable = dialog("ls {{dir}}", TargetChoice::All);
    assert_eq!(with_variable.blocked(), Some(Blocked::EmptyVariable));
    with_variable.prompt.set("dir", "/var".to_string());
    assert_eq!(with_variable.blocked(), None);
    assert_eq!(with_variable.command().unwrap(), "ls '/var'");
}

#[test]
fn send_to_terminal_needs_exactly_one_connected_target_that_runs_commands() {
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&["a"]))).send_target().as_deref(), Some("a"));
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&["b"]))).send_target(), None);
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&["ftp"]))).send_target(), None);
    assert_eq!(dialog("df", TargetChoice::Chosen(set(&["a", "b"]))).send_target(), None);
    assert_eq!(dialog("df", TargetChoice::Connected).send_target(), None);
}

#[test]
fn a_run_that_failed_opens_its_output_by_itself() {
    let targets = list(&["ok", "bad"]);
    let mut view = RunView::new(1, "disk", "df -h", &targets);

    view.apply_outcome(1, "ok", SnippetOutcome::Finished(result(Some(0), "fine", "")));
    view.apply_outcome(1, "bad", SnippetOutcome::Finished(result(Some(2), "", "no such folder")));

    assert!(!view.rows[0].expanded);
    assert!(view.rows[1].expanded);
}

#[test]
fn servers_with_the_same_output_are_grouped_with_the_largest_group_first() {
    let mut view = RunView::new(1, "v", "uname -r", &list(&["a", "b", "c", "d"]));
    for (name, output) in [("a", "6.1\n"), ("b", "5.4\n"), ("c", "5.4")] {
        view.apply_outcome(1, name, SnippetOutcome::Finished(result(Some(0), output, "")));
    }

    let groups: Vec<Vec<&str>> = view.groups().into_iter().map(|group| group.connections).collect();

    assert_eq!(groups, [vec!["b", "c"], vec!["a"]]);
    assert_eq!(view.without_output(), ["d"]);
    assert!(view.comparable());
}

#[test]
fn a_difference_shows_what_is_added_and_what_is_missing() {
    let lines = diff_lines("one\ntwo\nthree", "one\n2\nthree\nfour").unwrap();

    assert_eq!(
        lines,
        [
            (LineMark::Same, "one"),
            (LineMark::Missing, "two"),
            (LineMark::OnlyHere, "2"),
            (LineMark::Same, "three"),
            (LineMark::OnlyHere, "four"),
        ]
    );
    assert!(diff_lines(&"x\n".repeat(DIFF_LINES + 1), "x").is_none());
}

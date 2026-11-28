use porthmos_core::Snippet;

use super::{run_title, target_note, targets_text};
use crate::snippets_view::{RunDialog, TargetChoice, TargetInfo};

fn dialog(choice: TargetChoice) -> RunDialog {
    let snippet = Snippet {
        name: "s".to_string(),
        folder: String::new(),
        tags: Vec::new(),
        description: String::new(),
        command: "df".to_string(),
        defaults: Default::default(),
    };
    let target = |name: &str, connected, runs_commands| TargetInfo { name: name.to_string(), connected, runs_commands };
    RunDialog::new(
        snippet,
        choice,
        vec![target("a", true, true), target("b", false, true), target("ftp", false, false)],
    )
}

#[test]
fn the_button_and_summary_count_connections_and_say_what_will_connect() {
    assert_eq!(run_title(1), "Run on 1 connection");
    assert_eq!(run_title(3), "Run on 3 connections");
    assert_eq!(targets_text(&dialog(TargetChoice::Connected)), "1 connection");
    assert_eq!(
        targets_text(&dialog(TargetChoice::All)),
        "3 connections \u{b7} 1 will be connected first \u{b7} 1 can't run commands"
    );
}

#[test]
fn a_row_notes_why_it_will_not_just_run() {
    let dialog = dialog(TargetChoice::All);

    assert_eq!(target_note(&dialog.targets[0]), None);
    assert_eq!(target_note(&dialog.targets[1]).as_deref(), Some("will connect"));
    assert_eq!(target_note(&dialog.targets[2]).as_deref(), Some("can't run commands"));
}

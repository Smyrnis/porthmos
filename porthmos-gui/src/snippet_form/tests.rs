use std::collections::BTreeMap;

use porthmos_core::{Snippet, SnippetProblem};

use super::{DraftChange, SnippetDraft, VariablePrompt};

fn snippet(command: &str, defaults: &[(&str, &str)]) -> Snippet {
    Snippet {
        name: "s".to_string(),
        command: command.to_string(),
        defaults: defaults.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
        ..Snippet::default()
    }
}

fn draft(name: &str, command: &str) -> SnippetDraft {
    SnippetDraft { name: name.to_string(), command: command.to_string(), ..SnippetDraft::default() }
}

#[test]
fn a_draft_trims_names_and_splits_tags_dropping_empty_and_repeated_ones() {
    let mut draft = draft("  nginx errors  ", "journalctl -u nginx");
    draft.apply(DraftChange::Tags(" nginx, logs ,, nginx ,".to_string()));
    draft.apply(DraftChange::Folder("  web ".to_string()));

    let snippet = draft.to_snippet().unwrap();

    assert_eq!(snippet.name, "nginx errors");
    assert_eq!(snippet.folder, "web");
    assert_eq!(snippet.tags, ["nginx", "logs"]);
}

#[test]
fn a_draft_with_no_name_or_no_command_is_rejected_with_the_core_reason() {
    assert_eq!(draft("", "df").to_snippet(), Err(SnippetProblem::EmptyName));
    assert_eq!(draft("a", "  ").to_snippet(), Err(SnippetProblem::EmptyCommand));
    assert_eq!(draft("a", "x\0").to_snippet(), Err(SnippetProblem::CommandHasNul));
}

#[test]
fn defaults_for_variables_that_left_the_command_are_dropped_and_empty_ones_too() {
    let mut draft = draft("a", "ls {{dir}}");
    draft.apply(DraftChange::Default("dir".to_string(), "/var".to_string()));
    draft.apply(DraftChange::Default("gone".to_string(), "x".to_string()));
    draft.apply(DraftChange::Default("empty".to_string(), String::new()));

    let snippet = draft.to_snippet().unwrap();

    assert_eq!(snippet.defaults, BTreeMap::from([("dir".to_string(), "/var".to_string())]));
}

#[test]
fn editing_a_snippet_round_trips_and_remembers_the_original_name() {
    let mut original = snippet("ls {{dir}}", &[("dir", "/tmp")]);
    original.tags = vec!["a".to_string(), "b".to_string()];
    original.folder = "f".to_string();
    original.description = "d".to_string();

    let draft = SnippetDraft::from_snippet(&original);

    assert_eq!(draft.original.as_deref(), Some("s"));
    assert_eq!(draft.tags_text, "a, b");
    assert_eq!(draft.variables(), ["dir"]);
    assert_eq!(draft.to_snippet().unwrap(), original);
}

#[test]
fn the_prompt_lists_each_variable_once_pre_filled_with_its_default() {
    let prompt = VariablePrompt::new(&snippet("a {{x}} {{y}} {{x}}", &[("y", "why")]));

    assert_eq!(prompt.names, ["x", "y"]);
    assert_eq!(prompt.values.get("x").map(String::as_str), Some(""));
    assert_eq!(prompt.values.get("y").map(String::as_str), Some("why"));
}

#[test]
fn the_prompt_resolves_with_quoting_and_ignores_unknown_names() {
    let mut prompt = VariablePrompt::new(&snippet("echo {{x}}", &[]));
    prompt.set("x", "a'b; $(id)".to_string());
    prompt.set("nope", "ignored".to_string());

    assert_eq!(prompt.resolved("echo {{x}}").unwrap(), r"echo 'a'\''b; $(id)'");
    assert!(!prompt.values.contains_key("nope"));
}

#[test]
fn a_command_without_variables_needs_no_prompt() {
    let prompt = VariablePrompt::new(&snippet("df -h", &[]));

    assert!(prompt.names.is_empty());
    assert_eq!(prompt.resolved("df -h").unwrap(), "df -h");
}

use std::{collections::BTreeMap, fs};

use super::*;

fn snippet(name: &str, command: &str) -> Snippet {
    Snippet { name: name.to_string(), command: command.to_string(), ..Snippet::default() }
}

fn names(snippets: &Snippets) -> Vec<String> {
    snippets.iter().map(|snippet| snippet.name.clone()).collect()
}

fn texts(warnings: &[crate::config::StartupWarning]) -> Vec<&str> {
    warnings.iter().map(|warning| warning.0.as_str()).collect()
}

#[test]
fn a_missing_file_is_empty() {
    let dir = tempfile::tempdir().unwrap();

    let (snippets, warnings) = load_from(&dir.path().join("snippets.toml")).unwrap();

    assert_eq!(snippets.iter().count(), 0);
    assert!(warnings.is_empty());
    assert!(!snippets.is_protected());
}

#[test]
fn a_saved_file_round_trips_every_field() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    let mut snippets = Snippets::default();
    let full = Snippet {
        name: "nginx errors".to_string(),
        folder: "web".to_string(),
        tags: vec!["nginx".to_string(), "logs".to_string()],
        description: "Last hour of nginx errors".to_string(),
        command: "journalctl -u nginx --since '{{since}}' -p err".to_string(),
        defaults: BTreeMap::from([("since".to_string(), "1 hour ago".to_string())]),
    };
    snippets.upsert(None, full.clone()).unwrap();
    snippets.upsert(None, snippet("disk", "df -h")).unwrap();

    save_to(&path, &snippets).unwrap();
    let (loaded, warnings) = load_from(&path).unwrap();

    assert!(warnings.is_empty());
    assert_eq!(names(&loaded), vec!["nginx errors", "disk"]);
    assert_eq!(loaded.get("nginx errors"), Some(&full));
}

#[test]
fn the_written_file_matches_the_documented_format() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    let mut snippets = Snippets::default();
    snippets
        .upsert(
            None,
            Snippet {
                name: "nginx errors".to_string(),
                folder: "web".to_string(),
                tags: vec!["nginx".to_string()],
                command: "journalctl -u nginx --since '{{since}}'".to_string(),
                defaults: BTreeMap::from([("since".to_string(), "1 hour ago".to_string())]),
                ..Snippet::default()
            },
        )
        .unwrap();

    save_to(&path, &snippets).unwrap();
    let written = fs::read_to_string(&path).unwrap();

    assert!(written.contains("[[snippet]]"), "{written}");
    assert!(written.contains("name = \"nginx errors\""), "{written}");
    assert!(written.contains("folder = \"web\""), "{written}");
    assert!(written.contains("[snippet.defaults]"), "{written}");
    assert!(written.contains("since = \"1 hour ago\""), "{written}");
    assert!(!written.contains("description"), "{written}");
}

#[test]
fn an_unparseable_file_is_set_aside_with_a_warning_and_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    fs::write(&path, "not [ valid").unwrap();

    let (snippets, warnings) = load_from(&path).unwrap();

    assert_eq!(snippets.iter().count(), 0);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].0.contains("snippets.toml.broken"), "{}", warnings[0].0);
    assert_eq!(fs::read_to_string(dir.path().join("snippets.toml.broken")).unwrap(), "not [ valid");
}

#[cfg(unix)]
#[test]
fn a_protected_file_refuses_every_change_and_is_never_overwritten() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let paths = crate::Paths::in_dir(dir.path());
    fs::create_dir_all(&paths.config_dir).unwrap();
    fs::write(paths.snippets_file(), "garbage [").unwrap();
    fs::set_permissions(&paths.config_dir, fs::Permissions::from_mode(0o500)).unwrap();
    if fs::File::create(paths.config_dir.join("probe")).is_ok() {
        fs::set_permissions(&paths.config_dir, fs::Permissions::from_mode(0o700)).unwrap();
        return;
    }

    let (mut snippets, _) = load(&paths).unwrap();
    fs::set_permissions(&paths.config_dir, fs::Permissions::from_mode(0o700)).unwrap();

    assert!(snippets.is_protected());
    assert_eq!(snippets.upsert(None, snippet("a", "b")), Err(SnippetsError::Protected));
    assert!(save_to(&paths.snippets_file(), &snippets).is_err());
    assert_eq!(fs::read_to_string(paths.snippets_file()).unwrap(), "garbage [");
}

#[cfg(unix)]
#[test]
fn the_file_is_written_with_private_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    let mut snippets = Snippets::default();
    snippets.upsert(None, snippet("a", "b")).unwrap();

    save_to(&path, &snippets).unwrap();

    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn names_are_unique_and_case_sensitive() {
    let mut snippets = Snippets::default();
    snippets.upsert(None, snippet("Disk", "df")).unwrap();

    assert_eq!(snippets.upsert(None, snippet("Disk", "du")), Err(SnippetsError::Duplicate));
    assert!(snippets.upsert(None, snippet("disk", "du")).is_ok());
    assert_eq!(snippets.iter().count(), 2);
}

#[test]
fn upsert_can_edit_and_rename_in_place_keeping_the_position() {
    let mut snippets = Snippets::default();
    snippets.upsert(None, snippet("a", "1")).unwrap();
    snippets.upsert(None, snippet("b", "2")).unwrap();
    snippets.upsert(None, snippet("c", "3")).unwrap();

    snippets.upsert(Some("b"), snippet("b2", "22")).unwrap();

    assert_eq!(names(&snippets), vec!["a", "b2", "c"]);
    assert_eq!(snippets.get("b2").unwrap().command, "22");
    assert_eq!(snippets.upsert(Some("b2"), snippet("a", "x")), Err(SnippetsError::Duplicate));
    assert_eq!(names(&snippets), vec!["a", "b2", "c"]);
}

#[test]
fn remove_returns_the_snippet_and_unknown_names_do_nothing() {
    let mut snippets = Snippets::default();
    snippets.upsert(None, snippet("a", "1")).unwrap();

    assert!(snippets.remove("zzz").is_none());
    assert_eq!(snippets.remove("a").unwrap().command, "1");
    assert_eq!(snippets.iter().count(), 0);
}

fn invalid(snippet: Snippet) -> Option<SnippetProblem> {
    match Snippets::default().upsert(None, snippet) {
        Err(SnippetsError::Invalid(problem)) => Some(problem),
        _ => None,
    }
}

#[test]
fn the_name_rules_hold_at_their_limits() {
    assert_eq!(invalid(snippet("", "x")), Some(SnippetProblem::EmptyName));
    assert_eq!(invalid(snippet("   ", "x")), Some(SnippetProblem::EmptyName));
    assert_eq!(invalid(snippet(&"n".repeat(MAX_NAME_CHARS + 1), "x")), Some(SnippetProblem::NameTooLong));
    assert_eq!(invalid(snippet(&"n".repeat(MAX_NAME_CHARS), "x")), None);
    assert_eq!(invalid(snippet(&"é".repeat(MAX_NAME_CHARS), "x")), None);
    assert_eq!(invalid(snippet("a\nb", "x")), Some(SnippetProblem::NameHasControl));
    assert_eq!(invalid(snippet("a\u{202e}b", "x")), Some(SnippetProblem::NameHasControl));
}

#[test]
fn the_folder_rules_hold_at_their_limits() {
    let with_folder = |folder: &str| Snippet { folder: folder.to_string(), ..snippet("a", "x") };

    assert_eq!(invalid(with_folder(&"f".repeat(MAX_FOLDER_CHARS + 1))), Some(SnippetProblem::FolderTooLong));
    assert_eq!(invalid(with_folder(&"f".repeat(MAX_FOLDER_CHARS))), None);
    assert_eq!(invalid(with_folder("a\tb")), Some(SnippetProblem::FolderHasControl));
    assert_eq!(invalid(with_folder("")), None);
}

#[test]
fn the_command_rules_hold_at_their_limits() {
    assert_eq!(invalid(snippet("a", "")), Some(SnippetProblem::EmptyCommand));
    assert_eq!(invalid(snippet("a", "  \n ")), Some(SnippetProblem::EmptyCommand));
    assert_eq!(invalid(snippet("a", &"c".repeat(MAX_COMMAND_BYTES + 1))), Some(SnippetProblem::CommandTooLong));
    assert_eq!(invalid(snippet("a", &"c".repeat(MAX_COMMAND_BYTES))), None);
    assert_eq!(invalid(snippet("a", "ls\0")), Some(SnippetProblem::CommandHasNul));
    assert_eq!(invalid(snippet("a", "echo a\necho b")), None);
}

#[test]
fn the_description_tag_and_default_rules_hold_at_their_limits() {
    let described = |text: String| Snippet { description: text, ..snippet("a", "x") };
    let tagged = |tags: Vec<String>| Snippet { tags, ..snippet("a", "x") };
    let defaulted =
        |value: &str| Snippet { defaults: BTreeMap::from([("v".to_string(), value.to_string())]), ..snippet("a", "x") };

    assert_eq!(invalid(described("d".repeat(MAX_DESCRIPTION_CHARS + 1))), Some(SnippetProblem::DescriptionTooLong));
    assert_eq!(invalid(described("d".repeat(MAX_DESCRIPTION_CHARS))), None);
    assert_eq!(invalid(tagged(vec!["t".to_string(); MAX_TAGS + 1])), Some(SnippetProblem::TooManyTags));
    assert_eq!(invalid(tagged(vec!["t".to_string(); MAX_TAGS])), None);
    assert_eq!(invalid(tagged(vec!["t".repeat(MAX_TAG_CHARS + 1)])), Some(SnippetProblem::BadTag));
    assert_eq!(invalid(tagged(vec!["t".repeat(MAX_TAG_CHARS)])), None);
    assert_eq!(invalid(tagged(vec![String::new()])), Some(SnippetProblem::BadTag));
    assert_eq!(invalid(tagged(vec!["a\nb".to_string()])), Some(SnippetProblem::BadTag));
    assert_eq!(invalid(defaulted(&"v".repeat(MAX_DEFAULT_BYTES + 1))), Some(SnippetProblem::BadDefault));
    assert_eq!(invalid(defaulted(&"v".repeat(MAX_DEFAULT_BYTES))), None);
    assert_eq!(invalid(defaulted("a\0b")), Some(SnippetProblem::BadDefault));
}

#[test]
fn the_store_holds_at_most_the_snippet_cap() {
    let mut snippets = Snippets::default();
    for number in 0..MAX_SNIPPETS {
        snippets.upsert(None, snippet(&format!("s{number}"), "x")).unwrap();
    }

    assert_eq!(snippets.upsert(None, snippet("one more", "x")), Err(SnippetsError::Full));
    assert!(snippets.upsert(Some("s0"), snippet("s0", "changed")).is_ok());
    assert_eq!(snippets.iter().count(), MAX_SNIPPETS);
}

#[test]
fn a_broken_entry_is_kept_in_the_file_with_a_warning_and_the_rest_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    fs::write(
        &path,
        "[[snippet]]\nname = \"good\"\ncommand = \"df\"\n\n[[snippet]]\nname = \"no command\"\n\n[[snippet]]\nname = \"good\"\ncommand = \"du\"\n",
    )
    .unwrap();

    let (mut snippets, warnings) = load_from(&path).unwrap();

    assert_eq!(names(&snippets), vec!["good"]);
    assert_eq!(warnings.len(), 2, "{:?}", texts(&warnings));
    assert!(texts(&warnings)[0].contains("no command"));
    assert!(texts(&warnings)[1].contains("good"));
    snippets.upsert(None, snippet("later", "x")).unwrap();
    save_to(&path, &snippets).unwrap();
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains("no command"), "{written}");
    assert!(written.contains("later"), "{written}");
}

#[test]
fn a_skipped_entry_is_written_back_untouched_by_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.toml");
    fs::write(&path, "[[snippet]]\nname = \"huge\"\ncommand = \"\"\nfolder = \"keep me\"\n").unwrap();

    let (snippets, _) = load_from(&path).unwrap();
    save_to(&path, &snippets).unwrap();

    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains("name = \"huge\""), "{written}");
    assert!(written.contains("folder = \"keep me\""), "{written}");
}

#[test]
fn problem_text_has_a_message_for_every_problem() {
    for problem in [
        SnippetProblem::EmptyName,
        SnippetProblem::NameTooLong,
        SnippetProblem::NameHasControl,
        SnippetProblem::FolderTooLong,
        SnippetProblem::FolderHasControl,
        SnippetProblem::EmptyCommand,
        SnippetProblem::CommandTooLong,
        SnippetProblem::CommandHasNul,
        SnippetProblem::DescriptionTooLong,
        SnippetProblem::TooManyTags,
        SnippetProblem::BadTag,
        SnippetProblem::BadDefault,
    ] {
        let text = problem_text(problem);
        assert!(!text.is_empty() && !text.starts_with("snippets."), "{problem:?}: {text}");
    }
}

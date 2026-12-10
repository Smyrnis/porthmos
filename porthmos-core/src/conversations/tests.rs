use chrono::TimeZone;

use super::*;

fn destination() -> Destination {
    Destination { provider: "anthropic".into(), address: None, local: false, remote_model: false }
}

fn talk(question: &str) -> Vec<Message> {
    vec![
        Message::user_text(question),
        Message {
            role: Role::Assistant,
            content: vec![
                Block::Text("looking".into()),
                Block::ToolUse { id: "a".into(), name: "read_file".into(), arguments: serde_json::json!({"p": 1}) },
            ],
        },
        Message {
            role: Role::User,
            content: vec![Block::ToolResult { id: "a".into(), text: "the contents".into(), is_error: false }],
        },
    ]
}

fn at(second: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(second, 0).unwrap()
}

fn saved(connection: &str, second: i64, question: &str) -> Saved {
    Saved::new(connection, at(second), destination(), talk(question))
}

#[test]
fn a_saved_conversation_comes_back_unchanged_and_private() {
    let dir = tempfile::tempdir().unwrap();
    let mut original = saved("web", 5, "  \nwhy is it slow?\nmore");
    original.remembered = vec!["df -h /".to_string()];

    save(dir.path(), "5-1", &original).unwrap();

    assert!(load(dir.path(), "web", "5-1") == Some(original));
    assert_eq!(list(dir.path(), "web")[0].title, "why is it slow?");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.path().join("5-1.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn the_transcript_pairs_each_tool_with_its_result() {
    let found = steps(&talk("hello"));

    assert_eq!(found.len(), 3);
    assert!(matches!(&found[2], SavedStep::Tool { output: Some(output), failed: false, .. }
        if output.as_str() == "the contents"));
    assert!(!format!("{found:?}").contains("hello"));
}

#[test]
fn one_connection_never_sees_or_deletes_anothers_conversations() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), "1-1", &saved("web", 1, "a")).unwrap();

    assert!(list(dir.path(), "db").is_empty());
    assert!(load(dir.path(), "db", "1-1").is_none());
    delete(dir.path(), "db", "1-1").unwrap();
    assert!(load(dir.path(), "web", "1-1").is_some());
}

#[test]
fn ids_cannot_leave_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    for id in ["", "../1", "1/2", "a", "1.json"] {
        assert!(save(dir.path(), id, &saved("web", 1, "a")).is_err(), "{id:?}");
        assert!(load(dir.path(), "web", id).is_none());
    }
}

#[test]
fn only_the_newest_are_kept_and_they_follow_a_rename() {
    let dir = tempfile::tempdir().unwrap();
    for index in 0..=MAX_PER_CONNECTION as i64 {
        save(dir.path(), &format!("{index}-1"), &saved("web", index, "a")).unwrap();
    }

    let kept = list(dir.path(), "web");
    assert_eq!(kept.len(), MAX_PER_CONNECTION);
    assert!(kept.iter().all(|info| info.id != "0-1"));

    rename(dir.path(), "web", "front").unwrap();
    assert_eq!(list(dir.path(), "front").len(), MAX_PER_CONNECTION);
    forget(dir.path(), "front").unwrap();
    assert!(list(dir.path(), "front").is_empty());
}

#[test]
fn a_name_given_to_a_chat_shows_in_the_list_and_survives_carrying_the_chat_on() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), "1", &saved("web", 1, "why is it down")).unwrap();
    assert_eq!(list(dir.path(), "web")[0].title, "why is it down");

    set_title(dir.path(), "web", "1", "  Nginx outage \n").unwrap();
    assert_eq!(list(dir.path(), "web")[0].title, "Nginx outage");

    save(dir.path(), "1", &saved("web", 2, "why is it down")).unwrap();
    assert_eq!(list(dir.path(), "web")[0].title, "Nginx outage");

    set_title(dir.path(), "web", "1", "").unwrap();
    assert_eq!(list(dir.path(), "web")[0].title, "why is it down");
    set_title(dir.path(), "db", "1", "stolen").unwrap();
    assert_eq!(list(dir.path(), "web")[0].title, "why is it down");
}

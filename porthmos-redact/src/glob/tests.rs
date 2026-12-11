use std::time::{Duration, Instant};

use super::*;

fn glob_matches(pattern: &str, path: &str) -> bool {
    Glob::new(pattern).matches_normalized(&normalize(path))
}

#[test]
fn a_star_stays_inside_one_path_component() {
    assert!(glob_matches("/srv/*/x", "/srv/app/x"));
    assert!(!glob_matches("/srv/*/x", "/srv/app/deeper/x"));
    assert!(glob_matches("*.pem", "/etc/ssl/server.pem"));
    assert!(!glob_matches("*.pem", "/etc/ssl/server.pem.bak"));
}

#[test]
fn a_double_star_crosses_components() {
    assert!(glob_matches("/srv/app/secrets/**", "/srv/app/secrets/db/prod.yml"));
    assert!(glob_matches("/srv/**/x", "/srv/a/b/c/x"));
    assert!(!glob_matches("/srv/app/secrets/**", "/srv/app/public/db.yml"));
}

#[test]
fn a_question_mark_is_one_character_but_never_a_slash() {
    assert!(glob_matches("/a/?", "/a/b"));
    assert!(!glob_matches("/a/?", "/a/bc"));
    assert!(!glob_matches("a?b", "a/b"));
}

#[test]
fn matching_ignores_case() {
    assert!(glob_matches("*.PEM", "/x/server.pem"));
    assert!(glob_matches(".env", "/x/.ENV"));
}

#[test]
fn backslashes_count_as_slashes() {
    assert!(glob_matches("/srv/*/x", "\\srv\\app\\x"));
    assert!(glob_matches("C:/Users/*/.env", "C:\\Users\\a\\.env"));
}

#[test]
fn a_pattern_without_a_slash_is_matched_against_the_file_name() {
    assert!(glob_matches("id_rsa", "/home/a/.ssh/id_rsa"));
    assert!(glob_matches(".env.*", "/srv/app/.env.production"));
    assert!(!glob_matches("id_rsa", "/home/a/id_rsa_backup"));
    assert!(!glob_matches("id_rsa", "/home/a/id_rsa/notes.txt"));
}

#[test]
fn a_pattern_with_a_slash_is_matched_against_the_whole_path() {
    assert!(!glob_matches("secrets/*", "/srv/app/secrets/x"));
    assert!(glob_matches("/srv/app/secrets/*", "/srv/app/secrets/x"));
}

#[test]
fn an_empty_pattern_matches_only_an_empty_path() {
    assert!(!glob_matches("", "/a"));
    assert!(glob_matches("", ""));
}

#[test]
fn many_stars_do_not_backtrack_catastrophically() {
    let pattern = format!("{}*b", "*a".repeat(30));
    let path = "a".repeat(40);
    let started = Instant::now();
    assert!(!glob_matches(&pattern, &path));
    assert!(started.elapsed() < Duration::from_millis(100), "took {:?}", started.elapsed());
    let pattern = format!("{}b", "**/a".repeat(20));
    let path = "a/".repeat(2000);
    let started = Instant::now();
    assert!(!glob_matches(&pattern, &path));
    assert!(started.elapsed() < Duration::from_millis(100), "took {:?}", started.elapsed());
}

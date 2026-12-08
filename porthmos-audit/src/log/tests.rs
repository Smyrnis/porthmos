use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;

use chrono::{DateTime, TimeZone, Utc};

use super::*;
use crate::record::{Actor, Entry, EntryError, Outcome};
use crate::{GENESIS, Verdict, verify};

fn fixed_clock() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 4, 5, 6, 7).unwrap()
}

fn entry(number: usize) -> Entry {
    Entry {
        actor: Actor::Agent("diagnostics".into()),
        action: "list_services".into(),
        connection: "prod-web-1".into(),
        environment: "prod".into(),
        outcome: Outcome::Ok,
        summary: format!("call {number}"),
        duration_ms: 5,
        output_bytes: 100,
        redactions: 0,
    }
}

fn file_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("audit.jsonl")
}

fn append_text(path: &Path, text: &str) {
    OpenOptions::new().append(true).create(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

fn lines_of(path: &Path) -> Vec<String> {
    fs::read_to_string(path).unwrap().lines().map(str::to_string).collect()
}

fn seqs(path: &Path) -> Vec<u64> {
    lines_of(path).iter().map(|line| serde_json::from_str::<Record>(line).unwrap().seq).collect()
}

#[test]
fn appended_records_form_an_intact_chain_across_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    for number in 0..3 {
        log.append(entry(number)).unwrap();
    }
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    for number in 3..5 {
        log.append(entry(number)).unwrap();
    }
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 5 });
    assert_eq!(seqs(&path), vec![0, 1, 2, 3, 4]);
}

#[test]
fn the_first_record_starts_at_genesis() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::open(&file_in(&dir), fixed_clock).unwrap();
    let record = log.append(entry(0)).unwrap();
    assert_eq!(record.seq, 0);
    assert_eq!(record.prev, GENESIS);
}

#[test]
fn opening_a_missing_file_creates_nothing_until_the_first_append() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state").join("deeper").join("audit.jsonl");
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    assert!(!path.exists());
    assert!(!dir.path().join("state").exists());
    log.append(entry(0)).unwrap();
    assert!(path.exists());
}

#[test]
fn the_clock_is_injected() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::open(&file_in(&dir), fixed_clock).unwrap();
    let record = log.append(entry(0)).unwrap();
    assert_eq!(record.time, fixed_clock());
    assert!(lines_of(&file_in(&dir))[0].contains(r#""time":"2026-03-04T05:06:07Z""#));
}

#[test]
fn the_path_is_the_one_given() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    assert_eq!(AuditLog::open(&path, fixed_clock).unwrap().path(), path.as_path());
}

#[test]
fn a_partial_last_line_is_followed_by_a_chain_break_and_the_log_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    log.append(entry(1)).unwrap();
    let partial = &lines_of(&path)[1][..40].to_string();
    append_text(&path, partial);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(2)).unwrap();
    assert_eq!(verify(&path).unwrap(), Verdict::Recovered { records: 4, faults: vec![3] });
    assert!(fs::read_to_string(&path).unwrap().contains(partial.as_str()));
    let lines = lines_of(&path);
    assert!(lines[3].contains(r#""action":"chain_break""#));
    assert!(lines[3].contains(r#""summary":"first broken line: 3""#));
    assert!(lines[3].contains(r#""actor":"system""#));
    assert!(lines[3].contains(r#""outcome":"failed""#));
}

#[test]
fn a_tampered_file_gets_a_chain_break_on_open_and_keeps_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    for number in 0..4 {
        log.append(entry(number)).unwrap();
    }
    let mut lines = lines_of(&path);
    lines[1] = lines[1].replace("call 1", "call X");
    let edited = lines[1].clone();
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    let before = lines_of(&path);
    AuditLog::open(&path, fixed_clock).unwrap();
    let after = lines_of(&path);
    assert_eq!(&after[..4], &before[..4]);
    assert_eq!(after[1], edited);
    assert_eq!(after.len(), 5);
    assert_eq!(verify(&path).unwrap(), Verdict::Recovered { records: 2, faults: vec![2] });
}

#[test]
fn opening_a_recovered_or_intact_file_adds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    let before = fs::read(&path).unwrap();
    AuditLog::open(&path, fixed_clock).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    append_text(&path, "damage\n");
    AuditLog::open(&path, fixed_clock).unwrap();
    let recovered = fs::read(&path).unwrap();
    AuditLog::open(&path, fixed_clock).unwrap();
    assert_eq!(fs::read(&path).unwrap(), recovered);
}

#[test]
fn a_file_that_is_all_damage_starts_a_new_chain_after_a_break() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    fs::write(&path, "garbage without a newline").unwrap();
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    let record = log.append(entry(0)).unwrap();
    assert_eq!(record.seq, 1);
    assert_eq!(verify(&path).unwrap(), Verdict::Recovered { records: 2, faults: vec![1] });
    assert!(fs::read_to_string(&path).unwrap().starts_with("garbage without a newline\n"));
}

#[test]
fn damage_that_appears_after_open_is_met_with_a_chain_break_on_the_next_append() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    append_text(&path, "{\"half\":");
    let record = log.append(entry(1)).unwrap();
    assert_eq!(record.seq, 2);
    assert_eq!(verify(&path).unwrap(), Verdict::Recovered { records: 3, faults: vec![2] });
}

#[test]
fn a_valid_last_record_without_a_newline_gets_one_before_the_next_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.trim_end_matches('\n')).unwrap();
    log.append(entry(1)).unwrap();
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 2 });
}

#[test]
fn a_last_line_over_the_size_limit_is_treated_as_damage() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    append_text(&path, &"x".repeat(200_000));
    let record = log.append(entry(1)).unwrap();
    assert_eq!(record.seq, 2);
    assert!(matches!(verify(&path).unwrap(), Verdict::Recovered { .. }));
}

#[test]
fn two_logs_on_the_same_file_keep_one_chain() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let first = AuditLog::open(&path, fixed_clock).unwrap();
    let second = AuditLog::open(&path, fixed_clock).unwrap();
    let mut workers = Vec::new();
    for worker in 0..4 {
        let log = if worker % 2 == 0 { first.clone() } else { second.clone() };
        workers.push(thread::spawn(move || {
            for number in 0..10 {
                log.append(entry(worker * 10 + number)).unwrap();
            }
        }));
    }
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 40 });
    assert_eq!(seqs(&path), (0..40).collect::<Vec<u64>>());
}

#[test]
fn an_oversized_or_control_character_summary_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    let too_long = Entry { summary: "a".repeat(501), ..entry(0) };
    assert!(matches!(log.append(too_long), Err(AuditError::Entry(EntryError::SummaryTooLong))));
    assert!(!path.exists());
    log.append(entry(1)).unwrap();
    let size = fs::metadata(&path).unwrap().len();
    let with_control = Entry { summary: "a\nb".into(), ..entry(2) };
    assert!(matches!(log.append(with_control), Err(AuditError::Entry(EntryError::SummaryHasControlCharacter))));
    assert_eq!(fs::metadata(&path).unwrap().len(), size);
}

#[cfg(unix)]
#[test]
fn append_to_a_read_only_file_returns_an_io_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open(&path, fixed_clock).unwrap();
    log.append(entry(0)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    let before = fs::read(&path).unwrap();
    let result = log.append(entry(1));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(result, Err(AuditError::Io(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn the_file_is_not_world_readable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    AuditLog::open(&path, fixed_clock).unwrap().append(entry(0)).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_full_log_is_rotated_with_the_chain_carried_across_and_old_files_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open_with_limit(&path, fixed_clock, 600).unwrap();

    for number in 0..30 {
        log.append(entry(number)).unwrap();
    }

    assert!(numbered(&path, 5).exists());
    assert!(!numbered(&path, 6).exists());
    for file in [path.clone(), numbered(&path, 1), numbered(&path, 5)] {
        assert!(matches!(verify(&file).unwrap(), Verdict::Intact { .. }), "{file:?}");
    }
    let marker: crate::Record = serde_json::from_str(&lines_of(&path)[0]).unwrap();
    let last: crate::Record = serde_json::from_str(lines_of(&numbered(&path, 1)).last().unwrap()).unwrap();
    assert_eq!((marker.action.as_str(), marker.prev, marker.seq), ("rotate", last.hash, last.seq + 1));
}

#[test]
fn reading_continues_into_older_files_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open_with_limit(&path, fixed_clock, 600).unwrap();
    for number in 0..6 {
        log.append(entry(number)).unwrap();
    }

    let (records, verdict) = crate::read(&path, 100).unwrap();

    let calls: Vec<&str> =
        records.iter().filter(|record| record.action != "rotate").map(|record| record.summary.as_str()).collect();
    assert_eq!(calls, ["call 5", "call 4", "call 3", "call 2", "call 1", "call 0"]);
    assert!(matches!(verdict, Verdict::Intact { .. }), "{verdict:?}");
    assert_eq!(crate::read(&path, 2).unwrap().0.len(), 2);
}

#[test]
fn records_cut_from_the_end_of_an_older_file_are_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let path = file_in(&dir);
    let log = AuditLog::open_with_limit(&path, fixed_clock, 600).unwrap();
    for number in 0..6 {
        log.append(entry(number)).unwrap();
    }
    let older = numbered(&path, 1);
    let mut lines = lines_of(&older);
    lines.pop();
    fs::write(&older, format!("{}\n", lines.join("\n"))).unwrap();

    let (_, verdict) = crate::read(&path, 0).unwrap();

    assert!(matches!(verdict, Verdict::Broken { .. }), "{verdict:?}");
}

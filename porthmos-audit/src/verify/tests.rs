use std::fs;
use std::path::Path;

use chrono::{DateTime, TimeZone, Utc};

use super::*;
use crate::record::{Actor, Entry, Outcome, Record, seal};
use crate::{GENESIS, record_hash};

fn at(seconds: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, seconds).unwrap()
}

fn entry(number: u64) -> Entry {
    Entry {
        actor: Actor::System,
        action: "probe".into(),
        connection: String::new(),
        environment: String::new(),
        outcome: Outcome::Ok,
        summary: format!("record {number}"),
        duration_ms: 0,
        output_bytes: 0,
        redactions: 0,
    }
}

fn chain(count: u64) -> Vec<Record> {
    let mut records: Vec<Record> = Vec::new();
    for number in 0..count {
        let prev = records.last().map(|r| r.hash.clone()).unwrap_or_else(|| GENESIS.to_string());
        records.push(seal(entry(number), number, at(number as u32), &prev).unwrap());
    }
    records
}

fn lines(records: &[Record]) -> Vec<String> {
    records.iter().map(|r| serde_json::to_string(r).unwrap()).collect()
}

fn write_lines(path: &Path, lines: &[String]) {
    let mut text = lines.join("\n");
    text.push('\n');
    fs::write(path, text).unwrap();
}

fn file_with(lines: &[String]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    write_lines(&path, lines);
    (dir, path)
}

fn broken_at(verdict: Verdict) -> u64 {
    match verdict {
        Verdict::Broken { at_line, .. } => at_line,
        other => panic!("expected Broken, got {other:?}"),
    }
}

#[test]
fn an_intact_file_verifies() {
    let (_dir, path) = file_with(&lines(&chain(5)));
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 5 });
}

#[test]
fn a_missing_file_is_intact_with_no_records() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(verify(&dir.path().join("none.jsonl")).unwrap(), Verdict::Intact { records: 0 });
}

#[test]
fn an_empty_file_is_intact_with_no_records() {
    let (_dir, path) = file_with(&[]);
    fs::write(&path, "").unwrap();
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 0 });
}

#[test]
fn an_edit_in_place_is_found_at_its_line() {
    let mut text = lines(&chain(5));
    text[2] = text[2].replace("record 2", "record X");
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn a_deleted_middle_line_is_found_where_the_gap_is() {
    let mut text = lines(&chain(5));
    text.remove(2);
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn swapped_lines_are_found_at_the_first_of_them() {
    let mut text = lines(&chain(5));
    text.swap(1, 2);
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 2);
}

#[test]
fn a_truncated_last_line_is_found() {
    let text = lines(&chain(4));
    let mut body = text.join("\n");
    body.truncate(body.len() - 20);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    fs::write(&path, body).unwrap();
    assert_eq!(broken_at(verify(&path).unwrap()), 4);
}

#[test]
fn a_duplicated_line_is_found_at_the_copy() {
    let mut text = lines(&chain(4));
    let copy = text[1].clone();
    text.insert(2, copy);
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn an_inserted_forged_line_is_found() {
    let records = chain(4);
    let mut forged = records[1].clone();
    forged.summary = "forged".into();
    let mut text = lines(&records);
    text.insert(2, serde_json::to_string(&forged).unwrap());
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn a_forged_line_with_a_recomputed_hash_still_breaks_the_next_link() {
    let records = chain(4);
    let mut forged = records[1].clone();
    forged.summary = "forged".into();
    forged.hash = record_hash(&forged);
    let mut text = lines(&records);
    text[1] = serde_json::to_string(&forged).unwrap();
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn a_blank_line_a_binary_line_and_a_changed_layout_are_faults() {
    for bad in ["", "   ", "\u{0}\u{1}", "{}", "not json"] {
        let mut text = lines(&chain(3));
        text.insert(1, bad.to_string());
        let (_dir, path) = file_with(&text);
        assert_eq!(broken_at(verify(&path).unwrap()), 2, "line {bad:?}");
    }
    let mut text = lines(&chain(3));
    text[1] = text[1].replacen(",\"seq\"", ", \"seq\"", 1);
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 2);
}

#[test]
fn invalid_utf8_in_a_line_is_a_fault_and_not_an_error() {
    let records = chain(3);
    let mut bytes = lines(&records[..1]).join("\n").into_bytes();
    bytes.extend_from_slice(b"\n\xff\xfe\n");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    fs::write(&path, bytes).unwrap();
    assert_eq!(broken_at(verify(&path).unwrap()), 2);
}

#[test]
fn the_last_record_without_a_final_newline_still_verifies() {
    let text = lines(&chain(3)).join("\n");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    fs::write(&path, text).unwrap();
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 3 });
}

fn break_record(seq: u64, prev: &str, at_line: u64, time: DateTime<Utc>) -> Record {
    let entry = Entry {
        actor: Actor::System,
        action: "chain_break".into(),
        connection: String::new(),
        environment: String::new(),
        outcome: Outcome::Failed,
        summary: format!("first broken line: {at_line}"),
        duration_ms: 0,
        output_bytes: 0,
        redactions: 0,
    };
    seal(entry, seq, time, prev).unwrap()
}

#[test]
fn a_fault_followed_by_a_chain_break_is_recovered_and_lists_the_fault_line() {
    let records = chain(5);
    let mut text = lines(&records[..2]);
    text.push("this line was damaged".into());
    let tail = break_record(2, &records[1].hash, 3, at(30));
    text.push(serde_json::to_string(&tail).unwrap());
    let next = seal(entry(3), 3, at(31), &tail.hash).unwrap();
    text.push(serde_json::to_string(&next).unwrap());
    let (_dir, path) = file_with(&text);
    assert_eq!(verify(&path).unwrap(), Verdict::Recovered { records: 4, faults: vec![3] });
}

#[test]
fn a_chain_break_without_any_fault_is_still_intact() {
    let records = chain(2);
    let mut text = lines(&records);
    let tail = break_record(2, &records[1].hash, 0, at(30));
    text.push(serde_json::to_string(&tail).unwrap());
    let (_dir, path) = file_with(&text);
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 3 });
}

#[test]
fn a_new_fault_after_a_recovered_one_is_reported_as_broken() {
    let records = chain(3);
    let mut text = lines(&records[..1]);
    text.push("damage one".into());
    let tail = break_record(1, &records[0].hash, 2, at(30));
    text.push(serde_json::to_string(&tail).unwrap());
    text.push("damage two".into());
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 4);
}

#[test]
fn a_chain_break_whose_own_hash_is_wrong_does_not_recover_anything() {
    let records = chain(2);
    let mut text = lines(&records);
    text.push("damage".into());
    let mut tail = break_record(2, &records[1].hash, 3, at(30));
    tail.hash = GENESIS.to_string();
    text.push(serde_json::to_string(&tail).unwrap());
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn a_chain_break_from_an_agent_is_not_trusted() {
    let records = chain(2);
    let mut text = lines(&records);
    text.push("damage".into());
    let entry = Entry { actor: Actor::Agent("diagnostics".into()), action: "chain_break".into(), ..entry(2) };
    let forged = seal(entry, 2, at(30), &records[1].hash).unwrap();
    text.push(serde_json::to_string(&forged).unwrap());
    let (_dir, path) = file_with(&text);
    assert_eq!(broken_at(verify(&path).unwrap()), 3);
}

#[test]
fn verify_never_modifies_the_file() {
    let mut text = lines(&chain(4));
    text[1] = text[1].replace("record 1", "record X");
    let (_dir, path) = file_with(&text);
    let before = fs::read(&path).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let _ = verify(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
}

#[test]
fn chain_with_requested_then_ok_is_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.jsonl");
    let log = crate::AuditLog::open(&path, || at(0)).unwrap();
    log.append(Entry { outcome: Outcome::Requested, ..entry(0) }).unwrap();
    log.append(entry(1)).unwrap();
    assert_eq!(verify(&path).unwrap(), Verdict::Intact { records: 2 });
}

#[test]
fn reading_gives_the_newest_records_first_and_the_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.log");
    assert_eq!(read(&path, 5).unwrap(), (Vec::new(), Verdict::Intact { records: 0 }));
    let log = crate::AuditLog::open(&path, chrono::Utc::now).unwrap();
    for name in ["one", "two", "three"] {
        let entry = crate::Entry {
            actor: crate::Actor::User,
            action: name.to_string(),
            connection: String::new(),
            environment: String::new(),
            outcome: crate::Outcome::Ok,
            summary: String::new(),
            duration_ms: 0,
            output_bytes: 0,
            redactions: 0,
        };
        log.append(entry).unwrap();
    }

    let (records, verdict) = read(&path, 2).unwrap();

    assert_eq!(records.iter().map(|record| record.action.as_str()).collect::<Vec<_>>(), ["three", "two"]);
    assert_eq!(verdict, Verdict::Intact { records: 3 });
}

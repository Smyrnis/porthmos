use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;

use crate::log::{KEPT_FILES, lock_path, numbered};
use crate::record::{Actor, GENESIS, Record, record_hash};

const CHAIN_BREAK: &str = "chain_break";
pub(crate) const ROTATE: &str = "rotate";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Intact { records: u64 },
    Recovered { records: u64, faults: Vec<u64> },
    Broken { at_line: u64, reason: String },
}

pub(crate) struct Scan {
    pub verdict: Verdict,
    pub last_valid: Option<(u64, String)>,
}

pub(crate) fn read_record(line: &[u8]) -> Result<Record, &'static str> {
    let text = std::str::from_utf8(line).map_err(|_| "the line is not text")?;
    let record: Record = serde_json::from_str(text).map_err(|_| "the line is not a valid record")?;
    if record.to_line() != text {
        return Err("the line is not in the written layout");
    }
    if record_hash(&record) != record.hash {
        return Err("the record does not match its hash");
    }
    Ok(record)
}

fn is_chain_break(record: &Record) -> bool {
    record.action == CHAIN_BREAK && record.actor == Actor::System
}

pub(crate) fn scan(bytes: &[u8]) -> Scan {
    let mut expected_seq = 0u64;
    let mut expected_prev = GENESIS.to_string();
    let mut records = 0u64;
    let mut faults: Vec<u64> = Vec::new();
    let mut open_fault: Option<(u64, &'static str)> = None;
    let mut last_valid: Option<(u64, String)> = None;
    let mut lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    if lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    for (index, line) in lines.into_iter().enumerate() {
        let number = index as u64 + 1;
        let parsed = read_record(line);
        if let Ok(record) = &parsed {
            last_valid = Some((record.seq, record.hash.clone()));
        }
        let problem = match parsed {
            Ok(record) if number == 1 && record.action == ROTATE && record.actor == Actor::System => {
                expected_seq = record.seq + 1;
                expected_prev = record.hash;
                records += 1;
                None
            }
            Ok(record) if is_chain_break(&record) => {
                if let Some((first, _)) = open_fault.take() {
                    faults.push(first);
                }
                expected_seq = record.seq + 1;
                expected_prev = record.hash;
                records += 1;
                None
            }
            Ok(record) if record.seq != expected_seq => Some("the sequence number is wrong"),
            Ok(record) if record.prev != expected_prev => Some("the record does not follow the one before it"),
            Ok(record) => {
                expected_seq += 1;
                expected_prev = record.hash;
                records += 1;
                None
            }
            Err(reason) => Some(reason),
        };
        if let Some(reason) = problem {
            open_fault.get_or_insert((number, reason));
        }
    }
    let verdict = match open_fault {
        Some((at_line, reason)) => Verdict::Broken { at_line, reason: reason.to_string() },
        None if faults.is_empty() => Verdict::Intact { records },
        None => Verdict::Recovered { records, faults },
    };
    Scan { verdict, last_valid }
}

pub fn verify(path: &Path) -> std::io::Result<Verdict> {
    match fs::read(path) {
        Ok(bytes) => Ok(scan(&bytes).verdict),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Verdict::Intact { records: 0 }),
        Err(error) => Err(error),
    }
}

fn contents(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    match File::open(path) {
        Ok(mut file) => {
            file.read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn follows(newer: &[u8], older: &[u8]) -> bool {
    let first = newer.split(|byte| *byte == b'\n').next().and_then(|line| read_record(line).ok());
    match first {
        Some(first) if first.action == ROTATE && first.actor == Actor::System => {
            scan(older).last_valid.is_some_and(|(_, hash)| hash == first.prev)
        }
        _ => true,
    }
}

pub fn read(path: &Path, limit: usize) -> std::io::Result<(Vec<Record>, Verdict)> {
    let guard = File::open(lock_path(path)).ok();
    if let Some(guard) = &guard {
        guard.lock_shared()?;
    }
    let mut current = contents(path)?.unwrap_or_default();
    let mut verdict = scan(&current).verdict;
    let mut records = Vec::new();
    for older in 1..=KEPT_FILES + 1 {
        let newest = current.split(|byte| *byte == b'\n').rev().filter_map(|line| read_record(line).ok());
        records.extend(newest.take(limit - records.len()));
        if older > KEPT_FILES {
            break;
        }
        let Some(previous) = contents(&numbered(path, older))? else {
            break;
        };
        if !matches!(verdict, Verdict::Broken { .. }) {
            if !follows(&current, &previous) {
                let reason = "a log file does not follow the one before it".to_string();
                verdict = Verdict::Broken { at_line: 1, reason };
            } else if let broken @ Verdict::Broken { .. } = scan(&previous).verdict {
                verdict = broken;
            }
        }
        current = previous;
    }
    Ok((records, verdict))
}

#[cfg(test)]
mod tests;

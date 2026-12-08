use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;

use crate::record::{Actor, GENESIS, Record, record_hash};

const CHAIN_BREAK: &str = "chain_break";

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

pub fn read(path: &Path, limit: usize) -> std::io::Result<(Vec<Record>, Verdict)> {
    let mut bytes = Vec::new();
    match File::open(path) {
        Ok(mut file) => {
            file.lock_shared()?;
            let outcome = file.read_to_end(&mut bytes);
            let _ = file.unlock();
            outcome?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let newest = bytes.split(|byte| *byte == b'\n').rev().filter_map(|line| read_record(line).ok());
    Ok((newest.take(limit).collect(), scan(&bytes).verdict))
}

#[cfg(test)]
mod tests;

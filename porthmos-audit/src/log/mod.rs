use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::record::{Actor, Entry, EntryError, GENESIS, Outcome, Record, seal};
use crate::verify::{Verdict, read_record, scan, verify};

const BLOCK_BYTES: u64 = 4096;
const MAX_LINE_BYTES: usize = 64 * 1024;
const CHAIN_BREAK: &str = "chain_break";

#[derive(Debug)]
pub enum AuditError {
    Entry(EntryError),
    Io(std::io::Error),
}

impl std::fmt::Display for AuditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditError::Entry(error) => error.fmt(formatter),
            AuditError::Io(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for AuditError {}

impl From<EntryError> for AuditError {
    fn from(error: EntryError) -> AuditError {
        AuditError::Entry(error)
    }
}

impl From<std::io::Error> for AuditError {
    fn from(error: std::io::Error) -> AuditError {
        AuditError::Io(error)
    }
}

struct Inner {
    path: PathBuf,
    clock: fn() -> DateTime<Utc>,
}

#[derive(Clone)]
pub struct AuditLog {
    inner: Arc<Inner>,
}

enum Tail {
    Empty,
    Record { record: Box<Record>, terminated: bool },
    Damaged,
}

struct Next {
    text: String,
    seq: u64,
    prev: String,
}

fn chain_break_entry(first_broken_line: u64) -> Entry {
    Entry {
        actor: Actor::System,
        action: CHAIN_BREAK.to_string(),
        connection: String::new(),
        environment: String::new(),
        outcome: Outcome::Failed,
        summary: format!("first broken line: {first_broken_line}"),
        duration_ms: 0,
        output_bytes: 0,
        redactions: 0,
    }
}

fn read_tail(file: &mut File) -> std::io::Result<Tail> {
    let length = file.metadata()?.len();
    if length == 0 {
        return Ok(Tail::Empty);
    }
    let mut start = length;
    let mut buffer: Vec<u8> = Vec::new();
    let terminated = loop {
        let block = BLOCK_BYTES.min(start);
        start -= block;
        let mut chunk = vec![0u8; block as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&buffer);
        buffer = chunk;
        let trailing = buffer.last() == Some(&b'\n');
        let body = if trailing { &buffer[..buffer.len() - 1] } else { &buffer[..] };
        if body.contains(&b'\n') || start == 0 {
            break trailing;
        }
        if buffer.len() > MAX_LINE_BYTES + 1 {
            return Ok(Tail::Damaged);
        }
    };
    let body = if terminated { &buffer[..buffer.len() - 1] } else { &buffer[..] };
    let line = body.rsplit(|byte| *byte == b'\n').next().unwrap_or(&[]);
    if line.len() > MAX_LINE_BYTES {
        return Ok(Tail::Damaged);
    }
    Ok(match read_record(line) {
        Ok(record) => Tail::Record { record: Box::new(record), terminated },
        Err(_) => Tail::Damaged,
    })
}

impl AuditLog {
    pub fn open(path: &Path, clock: fn() -> DateTime<Utc>) -> std::io::Result<AuditLog> {
        let log = AuditLog { inner: Arc::new(Inner { path: path.to_path_buf(), clock }) };
        if let Verdict::Broken { .. } = verify(path)? {
            log.locked(|file| {
                let next = log.break_chain(file)?;
                if let Some(next) = next {
                    file.write_all(next.text.as_bytes())?;
                    file.sync_data()?;
                }
                Ok(())
            })
            .map_err(|error| match error {
                AuditError::Io(error) => error,
                AuditError::Entry(error) => std::io::Error::other(error),
            })?;
        }
        Ok(log)
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    pub fn append(&self, entry: Entry) -> Result<Record, AuditError> {
        seal(entry.clone(), 0, (self.inner.clock)(), GENESIS)?;
        self.locked(|file| {
            let mut next = match read_tail(file)? {
                Tail::Empty => Next { text: String::new(), seq: 0, prev: GENESIS.to_string() },
                Tail::Record { record, terminated } => Next {
                    text: if terminated { String::new() } else { "\n".to_string() },
                    seq: record.seq + 1,
                    prev: record.hash,
                },
                Tail::Damaged => {
                    self.break_chain(file)?.unwrap_or(Next { text: String::new(), seq: 0, prev: GENESIS.to_string() })
                }
            };
            let record = seal(entry, next.seq, (self.inner.clock)(), &next.prev)?;
            next.text.push_str(&record.to_line());
            next.text.push('\n');
            file.write_all(next.text.as_bytes())?;
            file.sync_data()?;
            Ok(record)
        })
    }

    fn break_chain(&self, file: &mut File) -> Result<Option<Next>, AuditError> {
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(0))?;
        file.read_to_end(&mut bytes)?;
        let scanned = scan(&bytes);
        let Verdict::Broken { at_line, .. } = scanned.verdict else {
            return Ok(None);
        };
        let (seq, prev) = scanned.last_valid.map(|(seq, hash)| (seq + 1, hash)).unwrap_or((0, GENESIS.to_string()));
        let marker = seal(chain_break_entry(at_line), seq, (self.inner.clock)(), &prev)?;
        let mut text = String::new();
        if !bytes.is_empty() && bytes.last() != Some(&b'\n') {
            text.push('\n');
        }
        text.push_str(&marker.to_line());
        text.push('\n');
        Ok(Some(Next { text, seq: marker.seq + 1, prev: marker.hash }))
    }

    fn locked<T>(&self, work: impl FnOnce(&mut File) -> Result<T, AuditError>) -> Result<T, AuditError> {
        if let Some(parent) = self.inner.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&self.inner.path)?;
        file.lock()?;
        let result = work(&mut file);
        let _ = file.unlock();
        result
    }
}

#[cfg(test)]
mod tests;

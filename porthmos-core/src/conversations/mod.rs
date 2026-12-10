use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::Result;
use chrono::{DateTime, Utc};
use porthmos_agent::ReleasedText;
use porthmos_monitor::hides_or_reorders_text;
use porthmos_provider::{Block, Message, Role};
use serde::{Deserialize, Serialize};

use crate::persist::write_atomic;

pub const MAX_PER_CONNECTION: usize = 50;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 80;
const VERSION: u32 = 1;
const EXTENSION: &str = "json";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Destination {
    pub provider: String,
    pub address: Option<String>,
    pub local: bool,
    pub remote_model: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Saved {
    version: u32,
    pub connection: String,
    pub updated: DateTime<Utc>,
    pub destination: Destination,
    pub messages: Vec<Message>,
    // A name the owner gave; otherwise the title comes from the first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remembered: Vec<String>,
}

impl Saved {
    pub fn new(connection: &str, updated: DateTime<Utc>, destination: Destination, messages: Vec<Message>) -> Self {
        Self {
            version: VERSION,
            connection: connection.to_string(),
            updated,
            destination,
            messages,
            title: None,
            remembered: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationInfo {
    pub id: String,
    pub title: String,
    pub updated: DateTime<Utc>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum SavedStep {
    User(String),
    Answer(String),
    Tool { id: String, name: String, arguments: serde_json::Value, output: Option<ReleasedText>, failed: bool },
}

impl std::fmt::Debug for SavedStep {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::User(_) => formatter.write_str("User(..)"),
            Self::Answer(_) => formatter.write_str("Answer(..)"),
            Self::Tool { id, name, failed, .. } => formatter
                .debug_struct("Tool")
                .field("id", id)
                .field("name", name)
                .field("failed", failed)
                .finish_non_exhaustive(),
        }
    }
}

pub fn steps(messages: &[Message]) -> Vec<SavedStep> {
    let mut steps: Vec<SavedStep> = Vec::new();
    for message in messages {
        for block in &message.content {
            match block {
                Block::Text(text) if message.role == Role::User => steps.push(SavedStep::User(text.clone())),
                Block::Text(text) => steps.push(SavedStep::Answer(text.clone())),
                Block::ToolUse { id, name, arguments } => steps.push(SavedStep::Tool {
                    id: id.clone(),
                    name: name.clone(),
                    arguments: arguments.clone(),
                    output: None,
                    failed: false,
                }),
                Block::ToolResult { id, text, is_error } => {
                    let wanted = steps.iter_mut().rev().find_map(|step| match step {
                        SavedStep::Tool { id: known, output, failed, .. } if known == id => Some((output, failed)),
                        _ => None,
                    });
                    if let Some((output, failed)) = wanted {
                        *output = Some(ReleasedText::new(text));
                        *failed = *is_error;
                    }
                }
                Block::Opaque { .. } => {}
            }
        }
    }
    steps
}

fn title(messages: &[Message]) -> String {
    let first = steps(messages).into_iter().find_map(|step| match step {
        SavedStep::User(text) => Some(text),
        _ => None,
    });
    let line = first.unwrap_or_default();
    let line = line.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim();
    line.chars()
        .filter(|character| !character.is_control() && !hides_or_reorders_text(*character))
        .take(MAX_TITLE_CHARS)
        .collect()
}

fn file(dir: &Path, id: &str) -> Option<PathBuf> {
    let safe = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-');
    safe.then(|| dir.join(id).with_extension(EXTENSION))
}

fn read(path: &Path) -> Option<Saved> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let saved: Saved = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (saved.version == VERSION).then_some(saved)
}

fn all(dir: &Path) -> Vec<(String, Saved)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let id = path.file_stem()?.to_str()?.to_string();
            (file(dir, &id).as_ref() == Some(&path)).then_some(())?;
            Some((id, read(&path)?))
        })
        .collect()
}

pub fn list(dir: &Path, connection: &str) -> Vec<ConversationInfo> {
    let mut found: Vec<ConversationInfo> = all(dir)
        .into_iter()
        .filter(|(_, saved)| saved.connection == connection)
        .map(|(id, saved)| ConversationInfo {
            id,
            title: saved.title.clone().unwrap_or_else(|| title(&saved.messages)),
            updated: saved.updated,
        })
        .collect();
    found.sort_by(|left, right| (right.updated, &right.id).cmp(&(left.updated, &left.id)));
    found
}

pub fn load(dir: &Path, connection: &str, id: &str) -> Option<Saved> {
    read(&file(dir, id)?).filter(|saved| saved.connection == connection)
}

fn write(path: &Path, saved: &Saved) -> Result<()> {
    write_atomic(path, &serde_json::to_vec(saved)?, 0o600)
}

pub fn save(dir: &Path, id: &str, saved: &Saved) -> Result<()> {
    let path = file(dir, id).ok_or_else(|| anyhow::anyhow!("not a conversation id"))?;
    // Carrying a chat on must not lose the name it was given.
    let kept = saved.title.is_none().then(|| read(&path).and_then(|old| old.title)).flatten();
    match kept {
        Some(title) => write(&path, &Saved { title: Some(title), ..saved.clone() })?,
        None => write(&path, saved)?,
    }
    for old in list(dir, &saved.connection).into_iter().skip(MAX_PER_CONNECTION) {
        delete(dir, &saved.connection, &old.id)?;
    }
    Ok(())
}

pub fn delete(dir: &Path, connection: &str, id: &str) -> Result<()> {
    if load(dir, connection, id).is_some()
        && let Some(path) = file(dir, id)
    {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn rename(dir: &Path, old: &str, new: &str) -> Result<()> {
    for (id, mut saved) in all(dir).into_iter().filter(|(_, saved)| saved.connection == old) {
        saved.connection = new.to_string();
        if let Some(path) = file(dir, &id) {
            write(&path, &saved)?;
        }
    }
    Ok(())
}

pub fn set_title(dir: &Path, connection: &str, id: &str, name: &str) -> Result<()> {
    let name: String = name
        .chars()
        .filter(|character| !character.is_control() && !hides_or_reorders_text(*character))
        .take(MAX_TITLE_CHARS)
        .collect();
    let name = name.trim();
    if let (Some(mut saved), Some(path)) = (load(dir, connection, id), file(dir, id)) {
        saved.title = (!name.is_empty()).then(|| name.to_string());
        write(&path, &saved)?;
    }
    Ok(())
}

pub fn forget(dir: &Path, connection: &str) -> Result<()> {
    for info in list(dir, connection) {
        delete(dir, connection, &info.id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

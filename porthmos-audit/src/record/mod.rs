use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

pub const FORMAT_VERSION: u32 = 1;
pub const MAX_SUMMARY_CHARS: usize = 500;
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    User,
    System,
    Agent(String),
}

impl Actor {
    fn text(&self) -> String {
        match self {
            Actor::User => "user".to_string(),
            Actor::System => "system".to_string(),
            Actor::Agent(role) => format!("agent:{role}"),
        }
    }

    fn parse(text: &str) -> Option<Actor> {
        match text {
            "user" => Some(Actor::User),
            "system" => Some(Actor::System),
            other => {
                other.strip_prefix("agent:").filter(|role| !role.is_empty()).map(|role| Actor::Agent(role.to_string()))
            }
        }
    }
}

impl Serialize for Actor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Actor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Actor, D::Error> {
        let text = String::deserialize(deserializer)?;
        Actor::parse(&text).ok_or_else(|| serde::de::Error::custom("unknown actor"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok,
    Failed,
    Denied,
    Cancelled,
    Approved,
    Declined,
    Requested,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub actor: Actor,
    pub action: String,
    pub connection: String,
    pub environment: String,
    pub outcome: Outcome,
    pub summary: String,
    pub duration_ms: u64,
    pub output_bytes: u64,
    pub redactions: u32,
}

mod seconds {
    use chrono::{DateTime, SecondsFormat, Utc};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(time: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&time.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DateTime<Utc>, D::Error> {
        let text = String::deserialize(deserializer)?;
        DateTime::parse_from_rfc3339(&text).map(|time| time.with_timezone(&Utc)).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub v: u32,
    pub seq: u64,
    #[serde(with = "seconds")]
    pub time: DateTime<Utc>,
    pub actor: Actor,
    pub action: String,
    pub connection: String,
    pub environment: String,
    pub outcome: Outcome,
    pub summary: String,
    pub duration_ms: u64,
    pub output_bytes: u64,
    pub redactions: u32,
    pub prev: String,
    pub hash: String,
}

#[derive(Serialize)]
struct Unsealed<'a> {
    v: u32,
    seq: u64,
    time: String,
    actor: &'a Actor,
    action: &'a str,
    connection: &'a str,
    environment: &'a str,
    outcome: Outcome,
    summary: &'a str,
    duration_ms: u64,
    output_bytes: u64,
    redactions: u32,
    prev: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryError {
    SummaryTooLong,
    SummaryHasControlCharacter,
}

impl std::fmt::Display for EntryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            EntryError::SummaryTooLong => "the audit summary is too long",
            EntryError::SummaryHasControlCharacter => "the audit summary has a control character",
        })
    }
}

impl std::error::Error for EntryError {}

pub fn record_hash(record: &Record) -> String {
    let body = Unsealed {
        v: record.v,
        seq: record.seq,
        time: record.time.to_rfc3339_opts(SecondsFormat::Secs, true),
        actor: &record.actor,
        action: &record.action,
        connection: &record.connection,
        environment: &record.environment,
        outcome: record.outcome,
        summary: &record.summary,
        duration_ms: record.duration_ms,
        output_bytes: record.output_bytes,
        redactions: record.redactions,
        prev: &record.prev,
    };
    let text = serde_json::to_string(&body).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(record.prev.as_bytes());
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn seal(entry: Entry, seq: u64, time: DateTime<Utc>, prev: &str) -> Result<Record, EntryError> {
    if entry.summary.chars().count() > MAX_SUMMARY_CHARS {
        return Err(EntryError::SummaryTooLong);
    }
    if entry.summary.chars().any(char::is_control) {
        return Err(EntryError::SummaryHasControlCharacter);
    }
    let mut record = Record {
        v: FORMAT_VERSION,
        seq,
        time,
        actor: entry.actor,
        action: entry.action,
        connection: entry.connection,
        environment: entry.environment,
        outcome: entry.outcome,
        summary: entry.summary,
        duration_ms: entry.duration_ms,
        output_bytes: entry.output_bytes,
        redactions: entry.redactions,
        prev: prev.to_string(),
        hash: String::new(),
    };
    record.hash = record_hash(&record);
    Ok(record)
}

impl Record {
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;

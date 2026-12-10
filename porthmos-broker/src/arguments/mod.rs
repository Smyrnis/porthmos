use std::fmt;
use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use crate::tool::FollowUp;

const FOLLOW_UP_CHARS: usize = 2000;

#[derive(Clone, PartialEq, Eq)]
pub enum ArgumentError {
    NotAnObject,
    Unknown(String),
    Missing(String),
    Invalid(String),
}

impl fmt::Display for ArgumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnObject => write!(formatter, "the arguments must be a JSON object"),
            Self::Unknown(field) => write!(formatter, "unknown argument `{field}`"),
            Self::Missing(field) => write!(formatter, "missing argument `{field}`"),
            Self::Invalid(field) => write!(formatter, "invalid argument `{field}`"),
        }
    }
}

impl fmt::Debug for ArgumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnObject => formatter.write_str("NotAnObject"),
            Self::Unknown(field) => write!(formatter, "Unknown({field})"),
            Self::Missing(field) => write!(formatter, "Missing({field})"),
            Self::Invalid(field) => write!(formatter, "Invalid({field})"),
        }
    }
}

impl std::error::Error for ArgumentError {}

pub struct Arguments<'a> {
    fields: &'a Map<String, Value>,
}

impl<'a> Arguments<'a> {
    pub fn new(value: &'a Value) -> Result<Arguments<'a>, ArgumentError> {
        value.as_object().map(|fields| Arguments { fields }).ok_or(ArgumentError::NotAnObject)
    }

    pub fn reject_unknown(&self, allowed: &[&str]) -> Result<(), ArgumentError> {
        match self.fields.keys().find(|key| !allowed.contains(&key.as_str())) {
            Some(key) => Err(ArgumentError::Unknown(key.clone())),
            None => Ok(()),
        }
    }

    pub fn text(&self, field: &str, max_chars: usize) -> Result<&'a str, ArgumentError> {
        self.optional_text(field, max_chars)?.ok_or_else(|| ArgumentError::Missing(field.to_string()))
    }

    pub fn optional_text(&self, field: &str, max_chars: usize) -> Result<Option<&'a str>, ArgumentError> {
        let invalid = || ArgumentError::Invalid(field.to_string());
        match self.fields.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => {
                if text.is_empty() || text.contains('\0') || text.chars().count() > max_chars {
                    return Err(invalid());
                }
                Ok(Some(text))
            }
            Some(_) => Err(invalid()),
        }
    }

    pub fn flag(&self, field: &str) -> Result<bool, ArgumentError> {
        match self.fields.get(field) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(ArgumentError::Invalid(field.to_string())),
        }
    }

    pub fn follow_up(&self) -> Result<FollowUp, ArgumentError> {
        let text = |field| self.optional_text(field, FOLLOW_UP_CHARS).map(|text| text.map(str::to_string));
        Ok(FollowUp { verify: text("verify")?, undo: text("undo")? })
    }

    pub fn number(&self, field: &str, range: RangeInclusive<u64>) -> Result<Option<u64>, ArgumentError> {
        match self.fields.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => match value.as_u64() {
                Some(number) if range.contains(&number) => Ok(Some(number)),
                _ => Err(ArgumentError::Invalid(field.to_string())),
            },
        }
    }
}

#[cfg(test)]
mod tests;

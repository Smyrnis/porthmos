use std::sync::{Arc, OnceLock};

use porthmos_core::LogLevel;
use regex::{Regex, RegexBuilder};

use super::StoredLine;

pub const MAX_PATTERN_CHARS: usize = 256;
const PATTERN_SIZE_LIMIT: usize = 1 << 20;

#[derive(Debug, Clone)]
pub struct Pattern(Arc<Regex>);

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

impl Eq for Pattern {}

fn compile(text: &str) -> Option<Pattern> {
    if text.chars().count() > MAX_PATTERN_CHARS {
        return None;
    }
    RegexBuilder::new(text)
        .case_insensitive(true)
        .size_limit(PATTERN_SIZE_LIMIT)
        .dfa_size_limit(PATTERN_SIZE_LIMIT)
        .build()
        .ok()
        .map(|regex| Pattern(Arc::new(regex)))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub text: String,
    pub regex: bool,
    pattern: OnceLock<Option<Pattern>>,
    pub error: bool,
    pub warn: bool,
    pub info: bool,
    pub debug: bool,
}

impl LogFilter {
    pub fn is_active(&self) -> bool {
        !self.text.trim().is_empty() || self.error || self.warn || self.info || self.debug
    }

    pub fn set_text(&mut self, text: String) {
        self.text = text;
        self.pattern = OnceLock::new();
    }

    pub fn toggle_regex(&mut self) {
        self.regex = !self.regex;
        self.pattern = OnceLock::new();
    }

    fn pattern(&self) -> Option<&Pattern> {
        self.pattern.get_or_init(|| compile(&self.text)).as_ref()
    }

    pub fn pattern_invalid(&self) -> bool {
        self.regex && !self.text.is_empty() && self.pattern().is_none()
    }

    fn text_passes(&self, haystack: &str) -> bool {
        if self.text.is_empty() {
            return true;
        }
        if !self.regex {
            return text_matches(haystack, &self.text);
        }
        self.pattern().is_some_and(|pattern| pattern.0.is_match(haystack))
    }

    pub fn toggle(&mut self, level: LogLevel) {
        match level {
            LogLevel::Error => self.error = !self.error,
            LogLevel::Warn => self.warn = !self.warn,
            LogLevel::Info => self.info = !self.info,
            LogLevel::Debug => self.debug = !self.debug,
            LogLevel::Unknown => {}
        }
    }

    pub fn level_on(&self, level: LogLevel) -> bool {
        match level {
            LogLevel::Error => self.error,
            LogLevel::Warn => self.warn,
            LogLevel::Info => self.info,
            LogLevel::Debug => self.debug,
            LogLevel::Unknown => false,
        }
    }

    pub fn passes(&self, stored: &StoredLine) -> bool {
        if !self.is_active() {
            return true;
        }
        stored.skipped.is_none() && self.level_passes(stored.line.level) && self.text_passes(&stored.line.text)
    }

    fn level_passes(&self, level: LogLevel) -> bool {
        let any = self.error || self.warn || self.info || self.debug;
        !any || self.level_on(level)
    }
}

pub fn text_matches(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.is_ascii() {
        return haystack.as_bytes().windows(needle.len()).any(|window| window.eq_ignore_ascii_case(needle.as_bytes()));
    }
    fold(haystack).contains(&fold(needle))
}

fn fold(text: &str) -> String {
    text.to_lowercase().replace('ς', "σ")
}

#[cfg(test)]
mod tests;

use std::sync::LazyLock;

use crate::glob::{Glob, normalize};
use crate::text::{MAX_INPUT_BYTES, Redacted, redact_text};

const BUILT_IN_GLOBS: &[&str] = &[
    ".env",
    ".env.*",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    ".netrc",
    ".pgpass",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    "credentials",
    "shadow",
    "gshadow",
    "*.kdbx",
];
const SSH_FOLDER: &str = ".ssh";
const SSH_PUBLIC_SUFFIX: &str = ".pub";
const SSH_PUBLIC_NAMES: &[&str] = &["known_hosts", "config", "authorized_keys"];
const PARENT: &str = "..";
const MAX_EXTRA_GLOB_CHARS: usize = 512;

static BUILT_INS: LazyLock<Vec<Glob>> =
    LazyLock::new(|| BUILT_IN_GLOBS.iter().map(|pattern| Glob::new(pattern)).collect());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WithheldReason {
    SecretPath,
    TooLarge,
    NotText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redaction {
    Clean(Redacted),
    Withheld(WithheldReason),
}

#[derive(Clone)]
pub struct PathRules {
    extras: Vec<Glob>,
}

impl PathRules {
    pub fn new(extra_globs: &[String]) -> PathRules {
        let extras = extra_globs
            .iter()
            .map(|pattern| pattern.trim())
            .filter(|pattern| !pattern.is_empty() && pattern.chars().count() <= MAX_EXTRA_GLOB_CHARS)
            .map(Glob::new)
            .collect();
        PathRules { extras }
    }

    pub fn withheld(&self, path: &str) -> bool {
        let normalized = normalize(path);
        let normalized = normalized.trim_end_matches('/');
        let mut components: Vec<&str> = normalized.split('/').collect();
        if components.contains(&PARENT) {
            return true;
        }
        let name = components.pop().unwrap_or("");
        if components.contains(&SSH_FOLDER) && !name.ends_with(SSH_PUBLIC_SUFFIX) && !SSH_PUBLIC_NAMES.contains(&name) {
            return true;
        }
        BUILT_INS.iter().chain(self.extras.iter()).any(|glob| glob.matches_normalized(normalized))
    }
}

pub fn redact_bytes(bytes: &[u8]) -> Redaction {
    if bytes.len() > MAX_INPUT_BYTES {
        return Redaction::Withheld(WithheldReason::TooLarge);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Redaction::Clean(redact_text(text)),
        _ => Redaction::Withheld(WithheldReason::NotText),
    }
}

pub fn redact_file(path: &str, bytes: &[u8], rules: &PathRules) -> Redaction {
    if rules.withheld(path) {
        return Redaction::Withheld(WithheldReason::SecretPath);
    }
    redact_bytes(bytes)
}

#[cfg(test)]
mod tests;

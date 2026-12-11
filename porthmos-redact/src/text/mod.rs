use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

pub const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;

const PLACEHOLDER_PREFIX: &str = "[REDACTED:";
const SECRET_NAME_PARTS: &str =
    "password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credential";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted {
    pub text: String,
    pub total: usize,
    pub kinds: BTreeMap<&'static str, usize>,
}

type Counts = BTreeMap<&'static str, usize>;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("built-in redaction pattern")
}

fn placeholder(kind: &str) -> String {
    format!("{PLACEHOLDER_PREFIX}{kind}]")
}

fn already_redacted(value: &str) -> bool {
    value.starts_with(PLACEHOLDER_PREFIX)
}

static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)")
});

static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?i)\b((?:proxy-)?authorization|set-cookie|cookie)(["']?[ \t]*:[ \t]*["']?)([^\r\n"']+)"#)
});

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?i)\b([a-z][a-z0-9+.\-]*://[^\s:/@"']+:)([^\s@/"']+)(@)"#));

static SECRET_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r#"(?i)\b([a-z0-9_.\-]*(?:{SECRET_NAME_PARTS})[a-z0-9_.\-]*|auth)(["']?[ \t]*[=:][ \t]*)(?:"([^"\r\n]*)"|'([^'\r\n]*)'|([^\s,;&"']+))"#
    ))
});

static TOKEN_SHAPES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    vec![
        ("aws_key", pattern(r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA|ANVA|AIPA)[A-Z0-9]{16}\b")),
        ("github_token", pattern(r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{22,255})")),
        ("slack_token", pattern(r"\bxox[abprs]-[A-Za-z0-9\-]{10,}")),
        ("stripe_key", pattern(r"\b[sr]k_live_[A-Za-z0-9]{16,}")),
        ("google_key", pattern(r"\bAIza[0-9A-Za-z_\-]{35}")),
        ("jwt", pattern(r"\beyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}")),
    ]
});

fn replace(
    text: &str, regex: &Regex, kind: &'static str, counts: &mut Counts, rebuild: impl Fn(&Captures) -> Option<String>,
) -> String {
    regex
        .replace_all(text, |captures: &Captures| match rebuild(captures) {
            Some(replacement) => {
                *counts.entry(kind).or_default() += 1;
                replacement
            }
            None => captures[0].to_string(),
        })
        .into_owned()
}

fn rebuild_secret_value(captures: &Captures) -> Option<String> {
    let (quote, value) = if let Some(value) = captures.get(3) {
        ("\"", value.as_str())
    } else if let Some(value) = captures.get(4) {
        ("'", value.as_str())
    } else {
        ("", captures.get(5)?.as_str())
    };
    if value.is_empty() || already_redacted(value) {
        return None;
    }
    Some(format!("{}{}{quote}{}{quote}", &captures[1], &captures[2], placeholder("secret_value")))
}

pub fn redact_text(text: &str) -> Redacted {
    redact(text, false)
}

/// Like [`redact_text`], for what a person typed. In running text a word such as "token" or "password"
/// followed by a colon is usually just a word, so `name: value` is only removed when the value could be a
/// secret (a symbol, or a digit in a longer word, or a very long word); `name=value` and quoted values
/// always are.
pub fn redact_prose(text: &str) -> Redacted {
    redact(text, true)
}

fn looks_like_a_secret(value: &str) -> bool {
    let has_digit = value.chars().any(|character| character.is_ascii_digit());
    let has_symbol = value.chars().any(|character| !character.is_alphanumeric());
    has_symbol || (has_digit && value.chars().count() >= 8) || value.chars().count() >= 20
}

fn redact(text: &str, prose: bool) -> Redacted {
    let mut counts = Counts::new();
    let mut current = replace(text, &PRIVATE_KEY, "private_key", &mut counts, |_| Some(placeholder("private_key")));
    current = replace(&current, &AUTH_HEADER, "auth_header", &mut counts, |captures| {
        (!already_redacted(&captures[3]))
            .then(|| format!("{}{}{}", &captures[1], &captures[2], placeholder("auth_header")))
    });
    current = replace(&current, &URL_PASSWORD, "url_password", &mut counts, |captures| {
        (!already_redacted(&captures[2]))
            .then(|| format!("{}{}{}", &captures[1], placeholder("url_password"), &captures[3]))
    });
    current = replace(&current, &SECRET_VALUE, "secret_value", &mut counts, |captures| {
        let spoken = prose
            && captures.get(5).is_some_and(|value| captures[2].contains(':') && !looks_like_a_secret(value.as_str()));
        if spoken { None } else { rebuild_secret_value(captures) }
    });
    for (kind, regex) in TOKEN_SHAPES.iter() {
        current = replace(&current, regex, kind, &mut counts, |_| Some(placeholder(kind)));
    }
    let total = counts.values().sum();
    Redacted { text: current, total, kinds: counts }
}

#[cfg(test)]
mod tests;

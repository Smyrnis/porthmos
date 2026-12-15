use std::collections::BTreeMap;

use porthmos_audit::MAX_SUMMARY_CHARS;
use porthmos_redact::redact_text;
use serde_json::Value;

use crate::arguments::ArgumentError;
use crate::policy::Tier;

const MAX_LABEL_CHARS: usize = 64;
// Arguments whose value says what a call did on the server; others (file contents, free text) stay out of the log.
const RECORDED_VALUES: [&str; 4] = ["command", "path", "unit", "container"];
const MAX_VALUE_CHARS: usize = 200;
pub(crate) const HIDDEN_LABEL: &str = "(hidden)";

pub(crate) fn label(name: &str) -> String {
    let plain = (1..=MAX_LABEL_CHARS).contains(&name.len())
        && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_');
    if plain && redact_text(name).total == 0 { name.to_string() } else { HIDDEN_LABEL.to_string() }
}

pub(crate) fn safe_error(error: ArgumentError) -> ArgumentError {
    match error {
        ArgumentError::NotAnObject => ArgumentError::NotAnObject,
        ArgumentError::Unknown(field) => ArgumentError::Unknown(label(&field)),
        ArgumentError::Missing(field) => ArgumentError::Missing(label(&field)),
        ArgumentError::Invalid(field) => ArgumentError::Invalid(label(&field)),
    }
}

pub(crate) fn summary(tool: &str, arguments: &Value, problem: Option<&ArgumentError>) -> String {
    let mut text = label(tool);
    for (key, value) in sorted(arguments) {
        if text.len() > MAX_SUMMARY_CHARS {
            break;
        }
        text.push(' ');
        text.push_str(&label(key));
        if let Some(value) = value.as_str().filter(|_| RECORDED_VALUES.contains(&key.as_str())) {
            let one_line = value.split_whitespace().collect::<Vec<_>>().join(" ");
            text.push_str(": ");
            text.extend(redact_text(&one_line).text.chars().take(MAX_VALUE_CHARS));
        }
    }
    if let Some(problem) = problem {
        text.push_str("; ");
        text.push_str(&problem.to_string());
    }
    redact_text(&text).text.chars().filter(|character| !character.is_control()).take(MAX_SUMMARY_CHARS).collect()
}

/// What a read-only call does, in words, for the approval card: "read file /var/log/app.log". The generated
/// shell script behind it is not meant to be read.
pub(crate) fn readable(tool: &str, arguments: &Value) -> String {
    let mut text = tool.replace('_', " ");
    for (key, value) in sorted(arguments) {
        let shown = match value {
            Value::String(value) => value.split_whitespace().collect::<Vec<_>>().join(" "),
            Value::Number(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            _ => continue,
        };
        text.push_str(&format!(" {} {shown}", key.replace('_', " ")));
    }
    redact_text(&text).text.chars().filter(|character| !character.is_control()).take(MAX_VALUE_CHARS).collect()
}

/// By key name: a dependency keeps JSON objects in the order the model wrote them.
fn sorted(arguments: &Value) -> BTreeMap<&String, &Value> {
    arguments.as_object().into_iter().flatten().collect()
}

pub(crate) fn environment(tier: Option<Tier>) -> &'static str {
    match tier {
        Some(Tier::Dev) => "dev",
        Some(Tier::Staging) => "staging",
        Some(Tier::Prod) => "prod",
        None => "",
    }
}

#[cfg(test)]
mod tests;

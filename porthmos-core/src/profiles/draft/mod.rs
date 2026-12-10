use crate::i18n;
use std::{collections::BTreeMap, fmt};

use porthmos_vfs::{ConnectionForm, OptionKind};

use super::{ConnectionEntry, ConnectionProfile, EnvironmentTier, PASSWORD_MARKER, labels};

const REMOTE_PATH: &str = "remote_path";

#[derive(Clone, Default, PartialEq, Eq)]
pub enum SecretEdit {
    #[default]
    Keep,
    Replace(String),
    Clear,
}

impl fmt::Debug for SecretEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretEdit::Keep => write!(f, "Keep"),
            SecretEdit::Replace(_) => write!(f, "Replace(<redacted>)"),
            SecretEdit::Clear => write!(f, "Clear"),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProfileDraft {
    pub protocol: String,
    pub name: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub password: SecretEdit,
    pub remote_path: String,
    pub group: String,
    pub tags: String,
    pub environment: String,
    pub color: String,
    pub policy: String,
    pub local_model_only: bool,
    pub options: BTreeMap<String, String>,
    pub secret_options: BTreeMap<String, SecretEdit>,
}

impl fmt::Debug for ProfileDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileDraft")
            .field("protocol", &self.protocol)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password)
            .field("remote_path", &self.remote_path)
            .field("group", &self.group)
            .field("tags", &self.tags)
            .field("environment", &self.environment)
            .field("color", &self.color)
            .field("policy", &self.policy)
            .field("local_model_only", &self.local_model_only)
            .field("options", &self.options.keys().collect::<Vec<_>>())
            .field("secret_options", &self.secret_options)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftProblem {
    pub field: &'static str,
    pub message: String,
}

impl DraftProblem {
    fn new(field: &'static str, message: String) -> Self {
        Self { field, message }
    }
}

impl fmt::Display for DraftProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl PartialEq<&str> for DraftProblem {
    fn eq(&self, other: &&str) -> bool {
        self.message == *other
    }
}

impl PartialEq<String> for DraftProblem {
    fn eq(&self, other: &String) -> bool {
        &self.message == other
    }
}

fn required(value: &str, field: &'static str, label: &str, is_required: bool) -> Result<(), DraftProblem> {
    if is_required && value.is_empty() {
        Err(DraftProblem::new(field, i18n::text_with("draft.empty", &[("label", label)])))
    } else {
        Ok(())
    }
}

pub(crate) fn environment_word(text: &str) -> Result<Option<String>, DraftProblem> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    EnvironmentTier::parse(text)
        .map(|tier| Some(tier.as_str().to_string()))
        .ok_or_else(|| DraftProblem::new("environment", i18n::text("draft.environment")))
}

pub(crate) fn color_word(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn has_marker(original: Option<&ConnectionEntry>, marker: &str) -> bool {
    original.is_some_and(|entry| entry.in_keyring.iter().any(|saved| saved == marker))
}

fn required_secret(
    edit: &SecretEdit, field: &'static str, label: &str, is_required: bool, saved: bool, trim: bool,
) -> Result<(), DraftProblem> {
    match edit {
        SecretEdit::Replace(value) => required(if trim { value.trim() } else { value }, field, label, is_required),
        SecretEdit::Keep if saved => Ok(()),
        SecretEdit::Keep | SecretEdit::Clear => required("", field, label, is_required),
    }
}

impl ProfileDraft {
    pub fn validate(
        &self, form: &ConnectionForm, preserve_from: Option<&ConnectionEntry>,
    ) -> Result<ConnectionProfile, DraftProblem> {
        let name = self.name.trim();
        let host = self.host.trim();
        let username = self.username.trim();

        required(name, "name", "Name", true)?;
        required(host, "host", form.host.label, form.host.required)?;
        required(username, "username", form.username.label, form.username.required)?;
        let original = preserve_from.filter(|entry| entry.protocol == self.protocol);
        let password_saved = has_marker(original, PASSWORD_MARKER);
        required_secret(
            &self.password,
            "password",
            form.password.label,
            form.password.required,
            password_saved,
            false,
        )?;
        let port = self.port(form)?;
        let environment = match environment_word(&self.environment) {
            Err(_)
                if preserve_from.and_then(|entry| entry.environment.as_deref()) == Some(self.environment.as_str()) =>
            {
                Some(self.environment.clone())
            }
            other => other?,
        };

        let mut in_keyring = Vec::new();
        if password_saved && self.password == SecretEdit::Keep {
            in_keyring.push(PASSWORD_MARKER.to_string());
        }
        let mut options = BTreeMap::new();
        if let Some(original) = original {
            for (key, value) in &original.options {
                if key != REMOTE_PATH && form.option(key).is_none() {
                    options.insert(key.clone(), value.clone());
                }
            }
        }
        for field in &form.options {
            if field.kind == OptionKind::Secret {
                let edit = self.secret_options.get(field.key).cloned().unwrap_or_default();
                let saved = has_marker(original, field.key);
                required_secret(&edit, field.key, field.label, field.required, saved, true)?;
                if saved && edit == SecretEdit::Keep {
                    in_keyring.push(field.key.to_string());
                }
                continue;
            }
            let raw = self.options.get(field.key).map(String::as_str).unwrap_or_default();
            required(raw.trim(), field.key, field.label, field.required)?;
            if raw.trim().is_empty() {
                continue;
            }
            let value = raw.trim();
            match &field.kind {
                OptionKind::Choice { choices, .. } if !choices.iter().any(|choice| choice.value == value) => {
                    let labels: Vec<&str> = choices.iter().map(|choice| choice.label).collect();
                    return Err(DraftProblem::new(
                        field.key,
                        i18n::text_with("draft.choice", &[("label", field.label), ("choices", &labels.join(", "))]),
                    ));
                }
                OptionKind::Toggle { .. } if value != "true" && value != "false" => {
                    return Err(DraftProblem::new(
                        field.key,
                        i18n::text_with("draft.toggle", &[("label", field.label)]),
                    ));
                }
                _ => {}
            }
            options.insert(field.key.to_string(), value.to_string());
        }
        let remote_path = self.remote_path.trim();
        if !remote_path.is_empty() {
            options.insert(REMOTE_PATH.to_string(), remote_path.to_string());
        }

        Ok(ConnectionProfile {
            environment,
            local_model_only: self.local_model_only,
            color: color_word(&self.color),
            policy: crate::policy_name(&self.policy),
            name: name.to_string(),
            protocol: self.protocol.clone(),
            host: host.to_string(),
            port: Some(port),
            username: username.to_string(),
            group: labels::normalize_group(&self.group),
            tags: labels::parse_tags(&self.tags),
            in_keyring,
            options,
        })
    }

    fn port(&self, form: &ConnectionForm) -> Result<u16, DraftProblem> {
        let port = self.port.trim();
        if port.is_empty() {
            return Ok(form.port.default);
        }
        match port.parse::<u16>() {
            Ok(port) if port != 0 => Ok(port),
            _ => Err(DraftProblem::new("port", i18n::text_with("draft.port", &[("label", form.port.label)]))),
        }
    }
}

#[cfg(test)]
mod tests;

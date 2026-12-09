use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use std::collections::BTreeMap;
use std::fmt;

use porthmos_core::profiles::{ConnectionEntry, ProfileDraft, SecretEdit};
use porthmos_core::{ConnectionForm, OptionField, OptionKind, ProtocolInfo, ServerColor};

use super::trial::{TestPrompt, TestState};
use crate::dialogs::Typed;

const UNAVAILABLE_PORT: u16 = 22;
const PASSWORD: &str = "password";
const ENVIRONMENT: &str = "environment";
const COLOR: &str = "color";
const POLICY: &str = "policy";
const LOCAL_MODEL_ONLY: &str = "local_model_only";
const COMMON_KEYS: [&str; 12] = [
    POLICY,
    "protocol",
    "name",
    "group",
    "tags",
    ENVIRONMENT,
    LOCAL_MODEL_ONLY,
    "host",
    "port",
    "username",
    "password",
    "remote_path",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

pub fn environment_choices() -> Vec<Choice> {
    [("", "Not set"), ("dev", "Development"), ("staging", "Staging"), ("prod", "Production")]
        .into_iter()
        .map(|(value, label)| Choice { value: value.to_string(), label: tr(label) })
        .collect()
}

pub fn environment_choice(value: &str) -> Choice {
    let choices = environment_choices();
    choices.iter().find(|choice| choice.value == value).cloned().unwrap_or_else(|| choices[0].clone())
}

pub fn color_choices() -> Vec<Choice> {
    let named = ServerColor::ALL.into_iter().map(|color| {
        let label = match color {
            ServerColor::Pink => "Pink",
            ServerColor::Orange => "Orange",
            ServerColor::Yellow => "Yellow",
            ServerColor::Green => "Green",
            ServerColor::Blue => "Blue",
            ServerColor::Purple => "Purple",
        };
        (color.as_str(), label)
    });
    [("", "None")]
        .into_iter()
        .chain(named)
        .map(|(value, label)| Choice { value: value.to_string(), label: tr(label) })
        .collect()
}

pub fn color_choice(value: &str) -> Choice {
    let choices = color_choices();
    choices.iter().find(|choice| choice.value == value).cloned().unwrap_or_else(|| choices[0].clone())
}

pub fn policy_choices(names: &[String], assigned: &str) -> Vec<Choice> {
    let missing = (!assigned.is_empty() && !names.iter().any(|name| name == assigned)).then_some(assigned);
    let named = names.iter().map(String::as_str).chain(missing);
    std::iter::once(Choice { value: String::new(), label: tr("None") })
        .chain(named.map(|name| Choice { value: name.to_string(), label: name.to_string() }))
        .collect()
}

pub fn policy_choice(choices: &[Choice], assigned: &str) -> Choice {
    choices.iter().find(|choice| choice.value == assigned).unwrap_or(&choices[0]).clone()
}

pub fn saved_environment(entry: &ConnectionEntry) -> String {
    entry.tier().map(|tier| tier.as_str().to_string()).or_else(|| entry.environment.clone()).unwrap_or_default()
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

const SIGN_IN: [&str; 5] = ["username", "password", "identity_file", "key", "token"];
const ORGANIZE: [&str; 6] = ["group", "tags", "environment", "color", "policy", "local_model_only"];
const ADVANCED: [&str; 7] =
    ["remote_path", "passive", "proxy", "proxy_user", "proxy_password", "proxy_command", "proxy_jump"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Server,
    SignIn,
    Organize,
    Advanced,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::Server, Section::SignIn, Section::Organize, Section::Advanced];

    pub fn of(key: &str, required: bool) -> Section {
        if SIGN_IN.contains(&key) {
            Section::SignIn
        } else if ORGANIZE.contains(&key) {
            Section::Organize
        } else if ADVANCED.contains(&key) && !required {
            Section::Advanced
        } else {
            Section::Server
        }
    }

    pub fn title(self) -> String {
        tr(match self {
            Section::Server => "Server",
            Section::SignIn => "Sign in",
            Section::Organize => "Organize",
            Section::Advanced => "Advanced",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    Text(String),
    Secret { saved: bool, forgotten: bool, typed: bool },
    Choice { choices: Vec<Choice>, selected: Choice },
    Toggle(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldView {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub kind: FieldKind,
}

#[derive(Default)]
struct Secret {
    typed: Typed,
    forgotten: bool,
}

pub struct FormState {
    protocols: Vec<ProtocolInfo>,
    policies: Vec<String>,
    original: Option<ConnectionEntry>,
    protocol: String,
    values: BTreeMap<String, String>,
    secrets: BTreeMap<String, Secret>,
    port_untouched: bool,
    pub error: Option<String>,
    pub test: Option<TestState>,
    pub prompt: Option<TestPrompt>,
    pub discard_armed: bool,
    pub advanced: bool,
    opened: (String, BTreeMap<String, String>),
}

impl fmt::Debug for FormState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FormState")
            .field("protocol", &self.protocol)
            .field("original", &self.original.as_ref().map(|entry| &entry.name))
            .field("values", &self.values.keys().collect::<Vec<_>>())
            .field("secrets", &self.secrets.keys().collect::<Vec<_>>())
            .field("error", &self.error)
            .field("test", &self.test)
            .field("prompt", &self.prompt)
            .finish()
    }
}

fn form_in(protocols: &[ProtocolInfo], id: &str) -> ConnectionForm {
    protocols
        .iter()
        .find(|info| info.id == id)
        .map(|info| info.form.clone())
        .unwrap_or_else(|| ConnectionForm::standard(UNAVAILABLE_PORT))
}

fn default_text(field: &OptionField) -> Option<String> {
    match &field.kind {
        OptionKind::Text { default } => Some((*default).to_string()),
        OptionKind::Choice { default, .. } => Some((*default).to_string()),
        OptionKind::Toggle { default } => Some(default.to_string()),
        OptionKind::Secret => None,
    }
}

impl FormState {
    pub fn new(protocols: &[ProtocolInfo], original: Option<&ConnectionEntry>) -> Option<FormState> {
        let first = protocols.first()?;
        let protocol = original.map_or_else(|| first.id.to_string(), |entry| entry.protocol.clone());
        let form = form_in(protocols, &protocol);
        let mut values = BTreeMap::new();
        let mut port_untouched = true;
        match original {
            Some(entry) => {
                values.insert("name".to_string(), entry.name.clone());
                values.insert("group".to_string(), entry.group.clone().unwrap_or_default());
                values.insert("tags".to_string(), entry.tags.join(", "));
                values.insert(ENVIRONMENT.to_string(), saved_environment(entry));
                values.insert(COLOR.to_string(), entry.color.clone().unwrap_or_default());
                values.insert(POLICY.to_string(), entry.policy.clone().unwrap_or_default());
                values.insert(LOCAL_MODEL_ONLY.to_string(), entry.local_model_only.to_string());
                values.insert("host".to_string(), entry.host.clone());
                values.insert("port".to_string(), entry.port.to_string());
                values.insert("username".to_string(), entry.username.clone());
                values.insert("remote_path".to_string(), entry.options.get("remote_path").cloned().unwrap_or_default());
                for field in &form.options {
                    if let Some(saved) = entry.options.get(field.key) {
                        values.insert(field.key.to_string(), saved.clone());
                    }
                }
                port_untouched = entry.port == form.port.default;
            }
            None => {
                for key in ["name", "group", "tags", ENVIRONMENT, "host", "username", "remote_path"] {
                    values.insert(key.to_string(), String::new());
                }
                values.insert("port".to_string(), form.port.default.to_string());
                values.insert(LOCAL_MODEL_ONLY.to_string(), false.to_string());
            }
        }
        let mut state = FormState {
            protocols: protocols.to_vec(),
            policies: Vec::new(),
            original: original.cloned(),
            protocol,
            values,
            secrets: BTreeMap::new(),
            port_untouched,
            error: None,
            test: None,
            prompt: None,
            discard_armed: false,
            advanced: original.is_some_and(|entry| {
                ADVANCED.iter().any(|key| entry.options.get(*key).is_some_and(|value| !value.is_empty()))
            }),
            opened: Default::default(),
        };
        state.fill_defaults();
        state.opened = (state.protocol.clone(), state.values.clone());
        Some(state)
    }

    fn form(&self) -> ConnectionForm {
        form_in(&self.protocols, &self.protocol)
    }

    pub fn changed(&self) -> bool {
        !self.secrets.is_empty() || self.opened.0 != self.protocol || self.opened.1 != self.values
    }

    pub fn escape_discards(&mut self) -> bool {
        let discards = !self.changed() || self.discard_armed;
        self.discard_armed = !discards;
        discards
    }

    fn fill_defaults(&mut self) {
        for field in self.form().options {
            if let Some(default) = default_text(&field) {
                self.values.entry(field.key.to_string()).or_insert(default);
            }
        }
    }

    pub fn title(&self) -> String {
        tr(if self.original.is_some() { "Edit connection" } else { "Add connection" })
    }

    #[cfg(test)]
    pub fn protocol(&self) -> &str {
        &self.protocol
    }

    pub fn original_name(&self) -> Option<&str> {
        self.original.as_ref().map(|entry| entry.name.as_str())
    }

    pub fn protocol_choices(&self) -> Vec<Choice> {
        let mut choices: Vec<Choice> = self
            .protocols
            .iter()
            .map(|info| Choice { value: info.id.to_string(), label: info.display_name.to_string() })
            .collect();
        if !self.protocols.iter().any(|info| info.id == self.protocol) {
            choices.push(Choice {
                value: self.protocol.clone(),
                label: i18n::text_with("form.protocol_unavailable", &[("id", &self.protocol)]),
            });
        }
        choices
    }

    pub fn set_protocol(&mut self, id: &str) {
        if self.protocol == id {
            return;
        }
        let typed_port = self.values.get("port").map(|port| port.trim().to_string()).unwrap_or_default();
        self.protocol = id.to_string();
        if self.port_untouched || typed_port.is_empty() {
            let default = self.form().port.default;
            self.values.insert("port".to_string(), default.to_string());
            self.port_untouched = true;
        }
        self.fill_defaults();
        self.error = None;
    }

    pub fn set_text(&mut self, key: &str, value: String) {
        if key == "protocol" {
            self.set_protocol(&value);
            return;
        }
        if key == "port" {
            self.port_untouched = false;
        }
        self.values.insert(key.to_string(), value);
        self.error = None;
    }

    pub fn set_choice(&mut self, key: &str, value: &str) {
        self.set_text(key, value.to_string());
    }

    pub fn set_toggle(&mut self, key: &str, on: bool) {
        self.set_text(key, on.to_string());
    }

    pub fn set_secret(&mut self, key: &str, value: String) {
        let secret = self.secrets.entry(key.to_string()).or_default();
        secret.typed = Typed::new(value);
        secret.forgotten = false;
        self.error = None;
    }

    pub fn forget_secret(&mut self, key: &str) {
        let secret = self.secrets.entry(key.to_string()).or_default();
        secret.typed = Typed::default();
        secret.forgotten = true;
    }

    pub fn undo_forget_secret(&mut self, key: &str) {
        if let Some(secret) = self.secrets.get_mut(key) {
            secret.forgotten = false;
        }
    }

    pub fn secret_text(&self, key: &str) -> &str {
        self.secrets.get(key).map_or("", |secret| secret.typed.as_str())
    }

    fn saved(&self, key: &str) -> bool {
        self.original
            .as_ref()
            .is_some_and(|entry| entry.protocol == self.protocol && entry.in_keyring.iter().any(|saved| saved == key))
    }

    fn secret_edit(&self, key: &str) -> SecretEdit {
        let typed = self.secret_text(key);
        if !typed.is_empty() {
            SecretEdit::Replace(typed.to_string())
        } else if self.secrets.get(key).is_some_and(|secret| secret.forgotten) || !self.saved(key) {
            SecretEdit::Clear
        } else {
            SecretEdit::Keep
        }
    }

    fn secret_view(&self, key: &str, label: &str, required: bool) -> FieldView {
        let forgotten = self.secrets.get(key).is_some_and(|secret| secret.forgotten);
        let kind = FieldKind::Secret { saved: self.saved(key), forgotten, typed: !self.secret_text(key).is_empty() };
        FieldView { key: key.to_string(), label: label.to_string(), required, kind }
    }

    fn text_view(&self, key: &str, label: &str, required: bool) -> FieldView {
        let value = self.values.get(key).cloned().unwrap_or_default();
        FieldView { key: key.to_string(), label: label.to_string(), required, kind: FieldKind::Text(value) }
    }

    fn flag(&self) -> bool {
        self.values.get(LOCAL_MODEL_ONLY).is_some_and(|value| value == "true")
    }

    fn environment_view(&self) -> FieldView {
        let selected = environment_choice(self.values.get(ENVIRONMENT).map_or("", String::as_str));
        FieldView {
            key: ENVIRONMENT.to_string(),
            label: "Environment".to_string(),
            required: false,
            kind: FieldKind::Choice { choices: environment_choices(), selected },
        }
    }

    fn color_view(&self) -> FieldView {
        let selected = color_choice(self.values.get(COLOR).map_or("", String::as_str));
        FieldView {
            key: COLOR.to_string(),
            label: "Colour".to_string(),
            required: false,
            kind: FieldKind::Choice { choices: color_choices(), selected },
        }
    }

    pub fn with_policies(mut self, policies: Vec<String>) -> FormState {
        self.policies = policies;
        self
    }

    fn policy_view(&self) -> Option<FieldView> {
        let assigned = self.values.get(POLICY).map_or("", String::as_str);
        let choices = policy_choices(&self.policies, assigned);
        let selected = policy_choice(&choices, assigned);
        (choices.len() > 1).then(|| FieldView {
            key: POLICY.to_string(),
            label: "Agent policy".to_string(),
            required: false,
            kind: FieldKind::Choice { choices, selected },
        })
    }

    pub fn fields(&self) -> Vec<FieldView> {
        let form = self.form();
        let choices = self.protocol_choices();
        let selected = choices.iter().find(|choice| choice.value == self.protocol).cloned().unwrap();
        let mut fields = vec![
            FieldView {
                key: "protocol".to_string(),
                label: "Protocol".to_string(),
                required: false,
                kind: FieldKind::Choice { choices, selected },
            },
            self.text_view("name", "Name", true),
            self.text_view("group", "Group", false),
            self.text_view("tags", "Tags", false),
            self.environment_view(),
            FieldView {
                key: LOCAL_MODEL_ONLY.to_string(),
                label: "Never send to a cloud model".to_string(),
                required: false,
                kind: FieldKind::Toggle(self.flag()),
            },
            self.color_view(),
            self.text_view("host", form.host.label, form.host.required),
            self.text_view("port", form.port.label, false),
            self.text_view("username", form.username.label, form.username.required),
            self.secret_view(PASSWORD, form.password.label, form.password.required),
            self.text_view("remote_path", "Remote folder", false),
        ];
        for field in &form.options {
            fields.push(self.option_view(field));
        }
        if let Some(view) = self.policy_view() {
            let after = fields.iter().position(|field| field.key == COLOR).map_or(fields.len(), |at| at + 1);
            fields.insert(after, view);
        }
        fields
    }

    fn option_view(&self, field: &OptionField) -> FieldView {
        let value = self.values.get(field.key).cloned().unwrap_or_default();
        match &field.kind {
            OptionKind::Secret => self.secret_view(field.key, field.label, field.required),
            OptionKind::Text { .. } => self.text_view(field.key, field.label, field.required),
            OptionKind::Toggle { .. } => FieldView {
                key: field.key.to_string(),
                label: field.label.to_string(),
                required: field.required,
                kind: FieldKind::Toggle(value == "true"),
            },
            OptionKind::Choice { choices, default } => {
                let all: Vec<Choice> = choices
                    .iter()
                    .map(|choice| Choice { value: choice.value.to_string(), label: choice.label.to_string() })
                    .collect();
                let selected = all
                    .iter()
                    .find(|choice| choice.value == value)
                    .or_else(|| all.iter().find(|choice| choice.value == *default))
                    .cloned()
                    .unwrap_or_else(|| Choice { value: value.clone(), label: value });
                FieldView {
                    key: field.key.to_string(),
                    label: field.label.to_string(),
                    required: field.required,
                    kind: FieldKind::Choice { choices: all, selected },
                }
            }
        }
    }

    pub fn check(&self) -> Result<(), String> {
        self.draft().validate(&self.form(), self.original.as_ref()).map(|_| ()).map_err(|problem| problem.message)
    }

    pub fn draft(&self) -> ProfileDraft {
        let form = self.form();
        let text = |key: &str| self.values.get(key).cloned().unwrap_or_default();
        let mut draft = ProfileDraft {
            protocol: self.protocol.clone(),
            name: text("name"),
            host: text("host"),
            port: text("port"),
            username: text("username"),
            password: self.secret_edit(PASSWORD),
            remote_path: text("remote_path"),
            group: text("group"),
            tags: text("tags"),
            environment: text(ENVIRONMENT),
            color: text(COLOR),
            policy: text(POLICY),
            local_model_only: self.flag(),
            ..ProfileDraft::default()
        };
        for field in &form.options {
            debug_assert!(!COMMON_KEYS.contains(&field.key));
            if field.kind == OptionKind::Secret {
                draft.secret_options.insert(field.key.to_string(), self.secret_edit(field.key));
            } else {
                draft.options.insert(field.key.to_string(), text(field.key));
            }
        }
        draft
    }
}

#[cfg(test)]
mod tests;

use std::fmt;
use std::path::{Path, PathBuf};

use porthmos_core::i18n::label as tr;
use porthmos_core::{AuthorizedEntry, KeyKind, KeyNameProblem, LocalKey, Message, Passphrase};

const DEFAULT_NAME: &str = "id_ed25519";
const NAME_ATTEMPTS: usize = 99;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftProblem {
    Name(KeyNameProblem),
    Mismatch,
}

pub fn problem_text(problem: &DraftProblem) -> String {
    match problem {
        DraftProblem::Name(KeyNameProblem::Empty) => porthmos_core::i18n::text("keys.name.empty"),
        DraftProblem::Name(KeyNameProblem::TooLong) => porthmos_core::i18n::text("keys.name.too_long"),
        DraftProblem::Name(KeyNameProblem::BadCharacter) => porthmos_core::i18n::text("keys.name.bad_character"),
        DraftProblem::Name(KeyNameProblem::BadStart) => porthmos_core::i18n::text("keys.name.bad_start"),
        DraftProblem::Name(KeyNameProblem::EndsInPub) => porthmos_core::i18n::text("keys.name.ends_in_pub"),
        DraftProblem::Mismatch => tr("The two passphrases are different"),
    }
}

#[derive(Debug, Clone)]
pub enum DraftChange {
    Name(String),
    Kind(KeyKind),
    Comment(String),
    Passphrase(String),
    Confirm(String),
}

#[derive(Clone)]
pub struct KeyDraft {
    pub name: String,
    pub kind: KeyKind,
    pub comment: String,
    pub passphrase: Passphrase,
    pub confirm: Passphrase,
}

impl fmt::Debug for KeyDraft {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyDraft")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("comment", &self.comment)
            .finish_non_exhaustive()
    }
}

pub fn suggest_name(existing: &[LocalKey]) -> String {
    let taken = |name: &str| existing.iter().any(|key| key.name == name);
    if !taken(DEFAULT_NAME) {
        return DEFAULT_NAME.to_string();
    }
    (2..NAME_ATTEMPTS)
        .map(|number| format!("{DEFAULT_NAME}_{number}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| DEFAULT_NAME.to_string())
}

impl KeyDraft {
    pub fn new(existing: &[LocalKey]) -> Self {
        Self {
            name: suggest_name(existing),
            kind: KeyKind::Ed25519,
            comment: String::new(),
            passphrase: Passphrase::default(),
            confirm: Passphrase::default(),
        }
    }

    pub fn apply(&mut self, change: DraftChange) {
        match change {
            DraftChange::Name(text) => self.name = text,
            DraftChange::Kind(kind) => self.kind = kind,
            DraftChange::Comment(text) => self.comment = text,
            DraftChange::Passphrase(text) => self.passphrase = Passphrase::new(text),
            DraftChange::Confirm(text) => self.confirm = Passphrase::new(text),
        }
    }

    pub fn problem(&self) -> Option<DraftProblem> {
        if let Some(problem) = porthmos_core::key_name_problem(&self.name) {
            return Some(DraftProblem::Name(problem));
        }
        (self.passphrase.as_str() != self.confirm.as_str()).then_some(DraftProblem::Mismatch)
    }

    pub fn encrypted(&self) -> bool {
        !self.passphrase.as_str().is_empty()
    }
}

#[derive(Debug, Clone)]
pub enum ImportChange {
    Name(String),
    Passphrase(String),
}

#[derive(Clone)]
pub struct ImportDraft {
    pub path: PathBuf,
    pub name: String,
    pub passphrase: Passphrase,
}

impl fmt::Debug for ImportDraft {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImportDraft")
            .field("path", &self.path)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

pub fn name_from_file(path: &Path, existing: &[LocalKey]) -> String {
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    let cleaned: String =
        stem.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.') { character } else { '_' }
            })
            .collect::<String>()
            .trim_start_matches(['.', '-'])
            .to_string();
    let taken = |name: &str| existing.iter().any(|key| key.name == name);
    if cleaned.is_empty() || porthmos_core::key_name_problem(&cleaned).is_some() {
        return suggest_name(existing);
    }
    if !taken(&cleaned) {
        return cleaned;
    }
    (2..NAME_ATTEMPTS).map(|number| format!("{cleaned}_{number}")).find(|name| !taken(name)).unwrap_or(cleaned)
}

impl ImportDraft {
    pub fn new(path: PathBuf, existing: &[LocalKey]) -> Self {
        let name = name_from_file(&path, existing);
        Self { path, name, passphrase: Passphrase::default() }
    }

    pub fn apply(&mut self, change: ImportChange) {
        match change {
            ImportChange::Name(text) => self.name = text,
            ImportChange::Passphrase(text) => self.passphrase = Passphrase::new(text),
        }
    }

    pub fn problem(&self) -> Option<DraftProblem> {
        porthmos_core::key_name_problem(&self.name).map(DraftProblem::Name)
    }

    pub fn is_putty(&self) -> bool {
        self.path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ppk"))
    }
}

pub fn kind_label(kind: KeyKind) -> String {
    match kind {
        KeyKind::Ed25519 => tr("Ed25519 (recommended)"),
        KeyKind::Rsa3072 => tr("RSA 3072"),
        KeyKind::Rsa4096 => tr("RSA 4096"),
    }
}

#[derive(Debug, Clone)]
pub struct InstallDialog {
    pub key: LocalKey,
    pub targets: Vec<String>,
    pub chosen: Option<String>,
}

impl InstallDialog {
    pub fn new(key: LocalKey, targets: Vec<String>, preferred: Option<&str>) -> Self {
        let chosen = preferred
            .filter(|name| targets.iter().any(|target| target == name))
            .map(str::to_string)
            .or_else(|| (targets.len() == 1).then(|| targets[0].clone()));
        Self { key, targets, chosen }
    }

    pub fn can_install(&self) -> bool {
        self.chosen.is_some()
    }
}

#[derive(Debug, Clone)]
pub enum ServerList {
    Loading,
    Loaded(Vec<AuthorizedEntry>),
    Failed(Message),
}

#[derive(Debug, Clone)]
pub struct ServerKeys {
    pub connection: String,
    pub list: ServerList,
}

#[derive(Debug, Default)]
pub struct KeysState {
    pub keys: Vec<LocalKey>,
    pub loaded: bool,
    pub generating: bool,
    pub server: Option<ServerKeys>,
}

impl KeysState {
    pub fn apply_keys(&mut self, keys: Vec<LocalKey>) {
        self.keys = keys;
        self.loaded = true;
    }

    pub fn finish_generating(&mut self) {
        self.generating = false;
    }

    pub fn show_server(&mut self, connection: &str) {
        self.server = Some(ServerKeys { connection: connection.to_string(), list: ServerList::Loading });
    }

    pub fn apply_server(&mut self, connection: &str, outcome: Result<Vec<AuthorizedEntry>, Message>) {
        let list = match outcome {
            Ok(entries) => ServerList::Loaded(entries),
            Err(message) => ServerList::Failed(message),
        };
        match &mut self.server {
            Some(server) if server.connection == connection => server.list = list,
            None => self.server = Some(ServerKeys { connection: connection.to_string(), list }),
            Some(_) => {}
        }
    }

    pub fn forget_server(&mut self, connection: &str) {
        if self.server.as_ref().is_some_and(|server| server.connection == connection) {
            self.server = None;
        }
    }

    pub fn find(&self, name: &str) -> Option<&LocalKey> {
        self.keys.iter().find(|key| key.name == name)
    }
}

#[cfg(test)]
mod tests;

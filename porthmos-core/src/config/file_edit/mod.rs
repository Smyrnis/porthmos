use std::fs;
use std::io;
use std::path::Path;

use super::{RefreshTab, ReopenMode, UpdateMode};
use crate::theme::ThemeBase;
use porthmos_broker::CommandRules;

use crate::agent_policy::{AgentPolicies, mode_word};
use crate::config::RedactionSettings;
use porthmos_provider::{ProviderId, ProviderKind};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

const FILE_NAME: &str = "config.toml";
const THEME_FILE_NAME: &str = "theme.toml";
const NEW_FILE_MODE: u32 = 0o644;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    SetKey { action: String, chords: Vec<String> },
    SetAccent(Option<crate::theme::Rgb>),
    SetTextSize(u8),
    SetRowDensity(&'static str),
    SetGuiText { key: &'static str, value: Option<String> },
    ResetKey { action: String },
    SetEditor(Option<String>),
    SetTerminal(Option<String>),
    SetEmbeddedTerminal(bool),
    SetAutoUpload(bool),
    SetCompareLimitMib(u64),
    SetUpdateMode(UpdateMode),
    SetSearchPreview(bool),
    SetSearchMaxDepth(u64),
    SetSearchMaxResults(u64),
    SetReopenMode(ReopenMode),
    SetReconnect(bool),
    SetLockEnabled(bool),
    SetLockIdleMinutes(u64),
    SetRefreshAuto { tab: RefreshTab, auto: bool },
    SetRefreshInterval { tab: RefreshTab, seconds: u64 },
    SetLogsMaxLines(u32),
    SetLogsInitialLines(u32),
    SetThemeBase(ThemeBase),
    SetLanguage(Option<String>),
    SetAgentProvider(ProviderId),
    SetAgentModel(Option<String>),
    SetCommandRules(CommandRules),
    SetAgentPolicies(AgentPolicies),
    SetRedaction(RedactionSettings),
    SetEndpoint { provider: ProviderId, address: String, runs_here: bool, context_window: u64 },
    RemoveProvider(ProviderId),
}

impl Edit {
    fn file_name(&self) -> &'static str {
        match self {
            Edit::SetThemeBase(_) => THEME_FILE_NAME,
            _ => FILE_NAME,
        }
    }
}

fn syntax_error(file_name: &str, text: &str, error: &toml_edit::TomlError) -> String {
    let start = error.span().map_or(0, |span| span.start).min(text.len());
    let before = &text[..start];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |last| last.chars().count()) + 1;
    format!("{file_name} has a syntax error (line {line}, column {column}): {}", error.message())
}

fn section<'a>(root: &'a mut Table, path: &[&str], create: bool) -> Result<Option<&'a mut dyn TableLike>, String> {
    let mut current: &mut dyn TableLike = root;
    let mut trail = String::new();
    for (depth, name) in path.iter().enumerate() {
        if !trail.is_empty() {
            trail.push('.');
        }
        trail.push_str(name);
        if current.get(name).is_none() {
            if !create {
                return Ok(None);
            }
            let mut fresh = Table::new();
            fresh.set_implicit(depth + 1 < path.len());
            current.insert(name, Item::Table(fresh));
        }
        let next = current.get_mut(name).and_then(Item::as_table_like_mut);
        current = next.ok_or_else(|| format!("[{trail}] is not a table"))?;
    }
    Ok(Some(current))
}

fn provider_path(provider: &ProviderId) -> Vec<&str> {
    let mut path = vec!["providers", provider.kind().name()];
    path.extend(provider.name().filter(|_| provider.kind() == ProviderKind::Compatible));
    path
}

fn put(table: &mut dyn TableLike, key: &str, value: Value) {
    match table.get_mut(key) {
        Some(existing) => {
            let decor = existing.as_value().map(|old| old.decor().clone());
            *existing = Item::Value(value);
            if let (Some(decor), Some(new)) = (decor, existing.as_value_mut()) {
                *new.decor_mut() = decor;
            }
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
}

fn chord_value(chords: &[String]) -> Value {
    match chords {
        [only] => Value::from(only.as_str()),
        many => Value::Array(many.iter().map(String::as_str).collect::<Array>()),
    }
}

fn mode_text(mode: UpdateMode) -> &'static str {
    match mode {
        UpdateMode::Auto => "auto",
        UpdateMode::Notify => "notify",
        UpdateMode::Off => "off",
    }
}

fn set_in(document: &mut DocumentMut, path: &[&str], key: &str, value: Value) -> Result<(), String> {
    let table = section(document.as_table_mut(), path, true)?
        .ok_or_else(|| format!("could not create [{}] in {FILE_NAME}", path.join(".")))?;
    put(table, key, value);
    Ok(())
}

fn remove_in(document: &mut DocumentMut, path: &[&str], key: &str) -> Result<(), String> {
    let removed = match section(document.as_table_mut(), path, false)? {
        Some(table) => table.remove(key).is_some(),
        None => false,
    };
    if removed {
        prune(document, path)?;
    }
    Ok(())
}

fn prune(document: &mut DocumentMut, path: &[&str]) -> Result<(), String> {
    for depth in (1..=path.len()).rev() {
        let (parent_path, name) = (&path[..depth - 1], path[depth - 1]);
        let Some(parent) = section(document.as_table_mut(), parent_path, false)? else {
            return Ok(());
        };
        let empty = parent.get(name).and_then(Item::as_table_like).is_some_and(|table| table.is_empty());
        if !empty {
            return Ok(());
        }
        parent.remove(name);
    }
    Ok(())
}

pub fn apply(text: &str, edit: &Edit) -> Result<String, String> {
    let mut document: DocumentMut = text.parse().map_err(|error| syntax_error(edit.file_name(), text, &error))?;
    match edit {
        Edit::SetKey { action, chords } => {
            if chords.is_empty() {
                return Err("a shortcut needs at least one key".to_string());
            }
            set_in(&mut document, &["gui", "keys"], action, chord_value(chords))?;
        }
        Edit::ResetKey { action } => remove_in(&mut document, &["gui", "keys"], action)?,
        Edit::SetAccent(Some(color)) => set_in(&mut document, &["gui", "theme"], "accent", Value::from(color.hex()))?,
        Edit::SetAccent(None) => remove_in(&mut document, &["gui", "theme"], "accent")?,
        Edit::SetTextSize(size) => set_in(&mut document, &["gui"], "text_size", Value::from(i64::from(*size)))?,
        Edit::SetRowDensity(name) => set_in(&mut document, &["gui"], "row_density", Value::from(*name))?,
        // A free-text [gui] value; blank removes the key.
        Edit::SetGuiText { key, value } => match value.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => set_in(&mut document, &["gui"], key, Value::from(text))?,
            None => remove_in(&mut document, &["gui"], key)?,
        },
        Edit::SetEditor(editor) => match editor.as_deref().map(str::trim).filter(|editor| !editor.is_empty()) {
            Some(editor) => set_in(&mut document, &["edit"], "editor", Value::from(editor))?,
            None => remove_in(&mut document, &["edit"], "editor")?,
        },
        Edit::SetEmbeddedTerminal(on) => set_in(&mut document, &["terminal"], "embedded", Value::from(*on))?,
        Edit::SetTerminal(command) => match command.as_deref().map(str::trim).filter(|command| !command.is_empty()) {
            Some(command) => set_in(&mut document, &["terminal"], "command", Value::from(command))?,
            None => remove_in(&mut document, &["terminal"], "command")?,
        },
        Edit::SetAutoUpload(on) => set_in(&mut document, &["edit"], "auto_upload", Value::from(*on))?,
        Edit::SetCompareLimitMib(mib) => {
            set_in(&mut document, &["edit"], "compare_limit_mib", Value::from(i64::try_from(*mib).unwrap_or(i64::MAX)))?
        }
        Edit::SetUpdateMode(mode) => set_in(&mut document, &["update"], "mode", Value::from(mode_text(*mode)))?,
        Edit::SetReopenMode(mode) => set_in(&mut document, &["startup"], "reopen", Value::from(mode.id()))?,
        Edit::SetLockEnabled(on) => set_in(&mut document, &["lock"], "enabled", Value::from(*on))?,
        Edit::SetLockIdleMinutes(minutes) => {
            set_in(&mut document, &["lock"], "idle_minutes", Value::from(i64::try_from(*minutes).unwrap_or(i64::MAX)))?
        }
        Edit::SetReconnect(on) => set_in(&mut document, &["connection"], "reconnect", Value::from(*on))?,
        Edit::SetRefreshAuto { tab, auto } => {
            set_in(&mut document, &["refresh", tab.name()], "auto", Value::from(*auto))?
        }
        Edit::SetRefreshInterval { tab, seconds } => set_in(
            &mut document,
            &["refresh", tab.name()],
            "interval_seconds",
            Value::from(i64::try_from(*seconds).unwrap_or(i64::MAX)),
        )?,
        Edit::SetLogsMaxLines(lines) => set_in(&mut document, &["logs"], "max_lines", Value::from(i64::from(*lines)))?,
        Edit::SetLogsInitialLines(lines) => {
            set_in(&mut document, &["logs"], "initial_lines", Value::from(i64::from(*lines)))?
        }
        Edit::SetLanguage(language) => {
            set_in(&mut document, &["general"], "language", Value::from(language.as_deref().unwrap_or("auto")))?
        }
        Edit::SetAgentProvider(provider) => {
            set_in(&mut document, &["agent"], "provider", Value::from(provider.to_string()))?
        }
        Edit::SetAgentModel(model) => match model.as_deref().map(str::trim).filter(|model| !model.is_empty()) {
            Some(model) => set_in(&mut document, &["agent"], "model", Value::from(model))?,
            None => remove_in(&mut document, &["agent"], "model")?,
        },
        Edit::SetCommandRules(rules) => {
            for (key, list) in [("allow_commands", &rules.allow), ("deny_commands", &rules.deny)] {
                if list.is_empty() {
                    remove_in(&mut document, &["agent"], key)?;
                } else {
                    let list = list.iter().map(String::as_str).collect::<Array>();
                    set_in(&mut document, &["agent"], key, Value::Array(list))?;
                }
            }
        }
        Edit::SetAgentPolicies(policies) => {
            remove_in(&mut document, &["agent"], "policies")?;
            for (name, policy) in policies {
                let path = ["agent", "policies", name.as_str()];
                set_in(&mut document, &path, "mode", Value::from(mode_word(policy.mode)))?;
                for (key, list) in [("allow_commands", &policy.rules.allow), ("deny_commands", &policy.rules.deny)] {
                    if !list.is_empty() {
                        let list = list.iter().map(String::as_str).collect::<Array>();
                        set_in(&mut document, &path, key, Value::Array(list))?;
                    }
                }
            }
        }
        Edit::SetRedaction(redaction) => {
            remove_in(&mut document, &["redaction"], "never_send_paths")?;
            remove_in(&mut document, &["redaction"], "hosts")?;
            let hosts = redaction.hosts.iter().map(|(name, paths)| (Some(name.as_str()), paths));
            for (name, paths) in std::iter::once((None, &redaction.never_send_paths)).chain(hosts) {
                if paths.is_empty() {
                    continue;
                }
                let list = Value::Array(paths.iter().map(String::as_str).collect::<Array>());
                match name {
                    None => set_in(&mut document, &["redaction"], "never_send_paths", list)?,
                    Some(name) => set_in(&mut document, &["redaction", "hosts", name], "never_send_paths", list)?,
                }
            }
        }
        Edit::SetEndpoint { provider, address, runs_here, context_window } => {
            if provider.kind().is_server() {
                let path = provider_path(provider);
                set_in(&mut document, &path, "address", Value::from(address.as_str()))?;
                set_in(&mut document, &path, "runs_here", Value::from(*runs_here))?;
                let window = i64::try_from(*context_window).unwrap_or(i64::MAX);
                set_in(&mut document, &path, "context_window", Value::from(window))?;
            }
        }
        Edit::RemoveProvider(provider) => {
            if let Some((name, parent)) = provider_path(provider).split_last() {
                remove_in(&mut document, parent, name)?;
            }
        }
        Edit::SetThemeBase(base) => set_in(&mut document, &[], "base", Value::from(base.name()))?,
        Edit::SetSearchPreview(on) => set_in(&mut document, &["search"], "preview", Value::from(*on))?,
        Edit::SetSearchMaxDepth(depth) => {
            set_in(&mut document, &["search"], "max_depth", Value::from(i64::try_from(*depth).unwrap_or(i64::MAX)))?
        }
        Edit::SetSearchMaxResults(count) => {
            set_in(&mut document, &["search"], "max_results", Value::from(i64::try_from(*count).unwrap_or(i64::MAX)))?
        }
    }
    Ok(document.to_string())
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).map_or(NEW_FILE_MODE, |metadata| metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode_of(_path: &Path) -> u32 {
    NEW_FILE_MODE
}

pub fn save(path: &Path, edit: &Edit) -> Result<(), String> {
    let current = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    let updated = apply(&current, edit)?;
    if updated == current {
        return Ok(());
    }
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        fs::create_dir_all(folder).map_err(|error| format!("could not create {}: {error}", folder.display()))?;
    }
    crate::persist::write_atomic(path, updated.as_bytes(), mode_of(path))
        .map_err(|error| format!("could not write {}: {error:#}", path.display()))
}

#[cfg(test)]
mod tests;

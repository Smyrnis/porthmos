pub mod template;

use std::{collections::BTreeMap, path::Path};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::persist::{Loaded, read_or_set_aside, toml_problem, write_atomic};

pub const MAX_SNIPPETS: usize = 500;
pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_FOLDER_CHARS: usize = 80;
pub const MAX_COMMAND_BYTES: usize = 8192;
pub const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_TAGS: usize = 20;
pub const MAX_TAG_CHARS: usize = 40;
pub const MAX_DEFAULT_BYTES: usize = 1024;
pub const MAX_IMPORT_BYTES: u64 = 8 * 1024 * 1024;
pub const EXEC_PROTOCOLS: [&str; 2] = ["sftp", "scp"];

pub fn runs_commands(protocol: &str) -> bool {
    EXEC_PROTOCOLS.contains(&protocol)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Snippet {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub command: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub defaults: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetProblem {
    EmptyName,
    NameTooLong,
    NameHasControl,
    FolderTooLong,
    FolderHasControl,
    EmptyCommand,
    CommandTooLong,
    CommandHasNul,
    DescriptionTooLong,
    TooManyTags,
    BadTag,
    BadDefault,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetsError {
    Invalid(SnippetProblem),
    Duplicate,
    Full,
    Protected,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    pub taken: usize,
    pub invalid: usize,
    pub over_limit: usize,
}

fn hidden(character: char) -> bool {
    character.is_control() || porthmos_monitor::hides_or_reorders_text(character)
}

impl Snippet {
    pub fn validate(&self) -> Result<(), SnippetProblem> {
        if self.name.trim().is_empty() {
            return Err(SnippetProblem::EmptyName);
        }
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(SnippetProblem::NameTooLong);
        }
        if self.name.chars().any(hidden) {
            return Err(SnippetProblem::NameHasControl);
        }
        if self.folder.chars().count() > MAX_FOLDER_CHARS {
            return Err(SnippetProblem::FolderTooLong);
        }
        if self.folder.chars().any(hidden) {
            return Err(SnippetProblem::FolderHasControl);
        }
        if self.command.trim().is_empty() {
            return Err(SnippetProblem::EmptyCommand);
        }
        if self.command.len() > MAX_COMMAND_BYTES {
            return Err(SnippetProblem::CommandTooLong);
        }
        if self.command.contains('\0') {
            return Err(SnippetProblem::CommandHasNul);
        }
        if self.description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(SnippetProblem::DescriptionTooLong);
        }
        if self.tags.len() > MAX_TAGS {
            return Err(SnippetProblem::TooManyTags);
        }
        if self.tags.iter().any(|tag| tag.is_empty() || tag.chars().count() > MAX_TAG_CHARS || tag.chars().any(hidden))
        {
            return Err(SnippetProblem::BadTag);
        }
        if self.defaults.values().any(|value| value.len() > MAX_DEFAULT_BYTES || value.contains('\0')) {
            return Err(SnippetProblem::BadDefault);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snippets {
    items: Vec<Snippet>,
    skipped: Vec<Snippet>,
    protected: bool,
}

impl Snippets {
    #[cfg(test)]
    pub(crate) fn protected_for_test() -> Self {
        Self { items: Vec::new(), skipped: Vec::new(), protected: true }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Snippet> {
        self.items.iter()
    }

    pub fn get(&self, name: &str) -> Option<&Snippet> {
        self.items.iter().find(|snippet| snippet.name == name)
    }

    pub fn is_protected(&self) -> bool {
        self.protected
    }

    pub fn upsert(&mut self, original: Option<&str>, snippet: Snippet) -> Result<(), SnippetsError> {
        if self.protected {
            return Err(SnippetsError::Protected);
        }
        snippet.validate().map_err(SnippetsError::Invalid)?;
        let position = original.and_then(|name| self.items.iter().position(|existing| existing.name == name));
        let taken = self
            .items
            .iter()
            .enumerate()
            .any(|(index, existing)| existing.name == snippet.name && Some(index) != position);
        if taken {
            return Err(SnippetsError::Duplicate);
        }
        match position {
            Some(index) => self.items[index] = snippet,
            None if self.items.len() >= MAX_SNIPPETS => return Err(SnippetsError::Full),
            None => self.items.push(snippet),
        }
        Ok(())
    }

    pub fn import(&mut self, incoming: Vec<Snippet>) -> Result<Imported, SnippetsError> {
        if self.protected {
            return Err(SnippetsError::Protected);
        }
        let mut count = Imported::default();
        for snippet in incoming {
            match self.upsert(None, snippet) {
                Ok(()) => count.added += 1,
                Err(SnippetsError::Duplicate) => count.taken += 1,
                Err(SnippetsError::Full) => count.over_limit += 1,
                Err(SnippetsError::Invalid(_) | SnippetsError::Protected) => count.invalid += 1,
            }
        }
        Ok(count)
    }

    pub fn remove(&mut self, name: &str) -> Option<Snippet> {
        let position = self.items.iter().position(|snippet| snippet.name == name)?;
        Some(self.items.remove(position))
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct SnippetsFile {
    #[serde(default, rename = "snippet")]
    snippet: Vec<Snippet>,
}

pub fn problem_text(problem: SnippetProblem) -> String {
    let key = match problem {
        SnippetProblem::EmptyName => "empty_name",
        SnippetProblem::NameTooLong => "name_too_long",
        SnippetProblem::NameHasControl => "name_has_control",
        SnippetProblem::FolderTooLong => "folder_too_long",
        SnippetProblem::FolderHasControl => "folder_has_control",
        SnippetProblem::EmptyCommand => "empty_command",
        SnippetProblem::CommandTooLong => "command_too_long",
        SnippetProblem::CommandHasNul => "command_has_nul",
        SnippetProblem::DescriptionTooLong => "description_too_long",
        SnippetProblem::TooManyTags => "too_many_tags",
        SnippetProblem::BadTag => "bad_tag",
        SnippetProblem::BadDefault => "bad_default",
    };
    crate::i18n::text(&format!("snippets.problem.{key}"))
}

fn from_file(file: SnippetsFile) -> (Snippets, Vec<super::StartupWarning>) {
    let mut snippets = Snippets::default();
    let mut warnings = Vec::new();
    for raw in file.snippet {
        let kept = raw.clone();
        let label = raw.name.clone();
        let outcome = snippets.upsert(None, raw).map_err(|error| match error {
            SnippetsError::Invalid(problem) => problem_text(problem),
            SnippetsError::Duplicate => "another snippet already has the name".to_string(),
            SnippetsError::Full => format!("more than {MAX_SNIPPETS} snippets"),
            SnippetsError::Protected => String::new(),
        });
        if let Err(reason) = outcome {
            snippets.skipped.push(kept);
            warnings.push(super::StartupWarning(format!(
                "Skipped the snippet \"{label}\" in snippets.toml: {reason}; the entry stays in the file as written"
            )));
        }
    }
    (snippets, warnings)
}

pub fn load(paths: &crate::Paths) -> Result<(Snippets, Vec<super::StartupWarning>)> {
    load_from(&paths.snippets_file())
}

fn load_from(path: &Path) -> Result<(Snippets, Vec<super::StartupWarning>)> {
    Ok(
        match read_or_set_aside(path, "snippets", |text| {
            toml::from_str::<SnippetsFile>(text).map_err(|err| toml_problem(text, &err))
        }) {
            Loaded::Missing => (Snippets::default(), Vec::new()),
            Loaded::Ready(file) => from_file(file),
            Loaded::SetAside { warning, protected } => {
                (Snippets { items: Vec::new(), skipped: Vec::new(), protected }, vec![super::StartupWarning(warning)])
            }
        },
    )
}

pub fn read_import(path: &Path) -> Result<Vec<Snippet>> {
    let metadata = std::fs::metadata(path)?;
    anyhow::ensure!(metadata.is_file(), "not a file");
    anyhow::ensure!(metadata.len() <= MAX_IMPORT_BYTES, "the file is larger than 8 MiB");
    let text = std::fs::read_to_string(path)?;
    let file = toml::from_str::<SnippetsFile>(&text).map_err(|err| anyhow::anyhow!(toml_problem(&text, &err)))?;
    anyhow::ensure!(!file.snippet.is_empty(), "there are no snippets in it");
    Ok(file.snippet)
}

pub fn export_to(path: &Path, snippets: &Snippets) -> Result<usize> {
    let file = SnippetsFile { snippet: snippets.items.clone() };
    write_atomic(path, toml::to_string_pretty(&file)?.as_bytes(), 0o600)?;
    Ok(file.snippet.len())
}

pub fn save_to(path: &Path, snippets: &Snippets) -> Result<()> {
    if snippets.protected {
        anyhow::bail!("snippets.toml could not be read or set aside, so it was left alone");
    }
    let mut entries = snippets.items.clone();
    entries.extend(snippets.skipped.iter().cloned());
    let file = SnippetsFile { snippet: entries };
    write_atomic(path, toml::to_string_pretty(&file)?.as_bytes(), 0o600)
}

#[cfg(test)]
mod tests;

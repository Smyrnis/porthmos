use std::collections::BTreeMap;

use porthmos_core::{Snippet, SnippetProblem, snippet_template};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftChange {
    Name(String),
    Folder(String),
    Tags(String),
    Description(String),
    Command(String),
    Default(String, String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnippetDraft {
    pub original: Option<String>,
    pub name: String,
    pub folder: String,
    pub tags_text: String,
    pub description: String,
    pub command: String,
    pub defaults: BTreeMap<String, String>,
}

impl SnippetDraft {
    pub fn from_snippet(snippet: &Snippet) -> Self {
        Self {
            original: Some(snippet.name.clone()),
            name: snippet.name.clone(),
            folder: snippet.folder.clone(),
            tags_text: snippet.tags.join(", "),
            description: snippet.description.clone(),
            command: snippet.command.clone(),
            defaults: snippet.defaults.clone(),
        }
    }

    pub fn apply(&mut self, change: DraftChange) {
        match change {
            DraftChange::Name(value) => self.name = value,
            DraftChange::Folder(value) => self.folder = value,
            DraftChange::Tags(value) => self.tags_text = value,
            DraftChange::Description(value) => self.description = value,
            DraftChange::Command(value) => self.command = value,
            DraftChange::Default(name, value) => {
                self.defaults.insert(name, value);
            }
        }
    }

    pub fn variables(&self) -> Vec<String> {
        snippet_template::variables(&self.command)
    }

    pub fn to_snippet(&self) -> Result<Snippet, SnippetProblem> {
        let mut tags: Vec<String> = Vec::new();
        for tag in self.tags_text.split(',').map(str::trim).filter(|tag| !tag.is_empty()) {
            if !tags.iter().any(|known| known == tag) {
                tags.push(tag.to_string());
            }
        }
        let variables = self.variables();
        let defaults = self
            .defaults
            .iter()
            .filter(|(name, value)| variables.contains(name) && !value.is_empty())
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let snippet = Snippet {
            name: self.name.trim().to_string(),
            folder: self.folder.trim().to_string(),
            tags,
            description: self.description.trim().to_string(),
            command: self.command.clone(),
            defaults,
        };
        snippet.validate()?;
        Ok(snippet)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VariablePrompt {
    pub names: Vec<String>,
    pub values: BTreeMap<String, String>,
}

impl VariablePrompt {
    pub fn new(snippet: &Snippet) -> Self {
        let names = snippet_template::variables(&snippet.command);
        let values =
            names.iter().map(|name| (name.clone(), snippet.defaults.get(name).cloned().unwrap_or_default())).collect();
        Self { names, values }
    }

    pub fn set(&mut self, name: &str, value: String) {
        if let Some(slot) = self.values.get_mut(name) {
            *slot = value;
        }
    }

    pub fn resolved(&self, command: &str) -> Result<String, snippet_template::MissingVariable> {
        snippet_template::resolve(command, &self.values)
    }
}

#[cfg(test)]
mod tests;

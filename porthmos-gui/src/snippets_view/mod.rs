use std::collections::{BTreeSet, HashMap};

use porthmos_core::{RunId, Snippet, SnippetOutcome, SnippetResult, i18n::label as tr};

use crate::snippet_form::VariablePrompt;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TargetChoice {
    All,
    #[default]
    Connected,
    Chosen(BTreeSet<String>),
}

impl TargetChoice {
    pub fn resolve(&self, saved: &[String], connected: &BTreeSet<String>) -> Vec<String> {
        saved
            .iter()
            .filter(|name| match self {
                TargetChoice::All => true,
                TargetChoice::Connected => connected.contains(*name),
                TargetChoice::Chosen(chosen) => chosen.contains(*name),
            })
            .cloned()
            .collect()
    }

    pub fn toggled(&self, name: &str, saved: &[String], connected: &BTreeSet<String>) -> Self {
        let mut chosen: BTreeSet<String> = self.resolve(saved, connected).into_iter().collect();
        if !chosen.remove(name) {
            chosen.insert(name.to_string());
        }
        TargetChoice::Chosen(chosen)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetMode {
    All,
    Connected,
    Chosen,
}

impl TargetChoice {
    pub fn mode(&self) -> TargetMode {
        match self {
            TargetChoice::All => TargetMode::All,
            TargetChoice::Connected => TargetMode::Connected,
            TargetChoice::Chosen(_) => TargetMode::Chosen,
        }
    }

    pub fn with_mode(&self, mode: TargetMode, saved: &[String], connected: &BTreeSet<String>) -> Self {
        match mode {
            TargetMode::All => TargetChoice::All,
            TargetMode::Connected => TargetChoice::Connected,
            TargetMode::Chosen => TargetChoice::Chosen(self.resolve(saved, connected).into_iter().collect()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetInfo {
    pub name: String,
    pub connected: bool,
    pub runs_commands: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    NoTarget,
    EmptyVariable,
    NothingCanRun,
}

impl Blocked {
    pub fn text(&self) -> String {
        match self {
            Blocked::NoTarget => tr("Choose at least one connection"),
            Blocked::EmptyVariable => tr("Fill in every variable"),
            Blocked::NothingCanRun => tr("None of the chosen connections can run commands"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunDialog {
    pub snippet: Snippet,
    pub prompt: VariablePrompt,
    pub choice: TargetChoice,
    pub targets: Vec<TargetInfo>,
    pub picker_open: bool,
}

impl RunDialog {
    pub fn new(snippet: Snippet, choice: TargetChoice, targets: Vec<TargetInfo>) -> Self {
        let prompt = VariablePrompt::new(&snippet);
        Self { snippet, prompt, choice, targets, picker_open: false }
    }

    fn saved(&self) -> Vec<String> {
        self.targets.iter().filter(|target| target.runs_commands).map(|target| target.name.clone()).collect()
    }

    fn connected(&self) -> BTreeSet<String> {
        self.targets
            .iter()
            .filter(|target| target.connected && target.runs_commands)
            .map(|target| target.name.clone())
            .collect()
    }

    pub fn chosen(&self) -> Vec<String> {
        self.choice.resolve(&self.saved(), &self.connected())
    }

    pub fn is_chosen(&self, name: &str) -> bool {
        self.chosen().iter().any(|chosen| chosen == name)
    }

    pub fn set_mode(&mut self, mode: TargetMode) {
        self.choice = self.choice.with_mode(mode, &self.saved(), &self.connected());
    }

    pub fn toggle(&mut self, name: &str) {
        self.choice = self.choice.toggled(name, &self.saved(), &self.connected());
    }

    fn info(&self, name: &str) -> Option<&TargetInfo> {
        self.targets.iter().find(|target| target.name == name)
    }

    pub fn connect_count(&self) -> usize {
        self.chosen().iter().filter_map(|name| self.info(name)).filter(|t| !t.connected && t.runs_commands).count()
    }

    pub fn unsupported_count(&self) -> usize {
        self.chosen().iter().filter_map(|name| self.info(name)).filter(|target| !target.runs_commands).count()
    }

    pub fn command(&self) -> Result<String, porthmos_core::snippet_template::MissingVariable> {
        self.prompt.resolved(&self.snippet.command)
    }

    pub fn blocked(&self) -> Option<Blocked> {
        let chosen = self.chosen();
        if chosen.is_empty() {
            return Some(Blocked::NoTarget);
        }
        if self.prompt.values.values().any(String::is_empty) {
            return Some(Blocked::EmptyVariable);
        }
        if chosen.iter().all(|name| self.info(name).is_none_or(|target| !target.runs_commands)) {
            return Some(Blocked::NothingCanRun);
        }
        None
    }

    pub fn send_target(&self) -> Option<String> {
        match self.chosen().as_slice() {
            [only] if self.info(only).is_some_and(|target| target.connected && target.runs_commands) => {
                Some(only.clone())
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunPhase {
    Waiting,
    Connecting,
    Running,
    Done(SnippetResult),
    TimedOut,
    Cancelled,
    Unsupported(String),
    ConnectFailed(String),
    ConnectionLost,
    Failed(String),
}

impl RunPhase {
    pub fn is_running(&self) -> bool {
        matches!(self, RunPhase::Waiting | RunPhase::Connecting | RunPhase::Running)
    }

    pub fn status_text(&self) -> String {
        match self {
            RunPhase::Waiting => tr("waiting"),
            RunPhase::Connecting => tr("connecting"),
            RunPhase::Running => tr("running"),
            RunPhase::Done(result) => match result.status {
                Some(status) => format!("{} {status}", tr("exit")),
                None => tr("ended without an exit status"),
            },
            RunPhase::TimedOut => tr("timed out"),
            RunPhase::Cancelled => tr("cancelled"),
            RunPhase::ConnectionLost => tr("connection lost"),
            RunPhase::Unsupported(reason) | RunPhase::ConnectFailed(reason) | RunPhase::Failed(reason) => {
                reason.clone()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetRow {
    pub connection: String,
    pub phase: RunPhase,
    pub expanded: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunSummary {
    pub ok: usize,
    pub failed: usize,
    pub skipped: usize,
    pub running: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunView {
    pub run: RunId,
    pub snippet: String,
    pub command: String,
    pub rows: Vec<TargetRow>,
    pub comparing: bool,
}

pub const DIFF_LINES: usize = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct OutputGroup<'a> {
    pub connections: Vec<&'a str>,
    pub result: &'a SnippetResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMark {
    Same,
    OnlyHere,
    Missing,
}

fn same_output(left: &SnippetResult, right: &SnippetResult) -> bool {
    let shown = |result: &SnippetResult| {
        let hidden = (result.stdout_hidden, result.stderr_hidden);
        (result.status, result.stdout.trim_end().to_string(), result.stderr.trim_end().to_string(), hidden)
    };
    shown(left) == shown(right)
}

pub fn diff_lines<'a>(base: &'a str, other: &'a str) -> Option<Vec<(LineMark, &'a str)>> {
    let base: Vec<&str> = base.trim_end().lines().collect();
    let other: Vec<&str> = other.trim_end().lines().collect();
    if base.len() > DIFF_LINES || other.len() > DIFF_LINES {
        return None;
    }
    let mut common = vec![vec![0u16; other.len() + 1]; base.len() + 1];
    for i in (0..base.len()).rev() {
        for j in (0..other.len()).rev() {
            common[i][j] =
                if base[i] == other[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut lines) = (0, 0, Vec::new());
    while i < base.len() || j < other.len() {
        if i < base.len() && j < other.len() && base[i] == other[j] {
            lines.push((LineMark::Same, other[j]));
            (i, j) = (i + 1, j + 1);
        } else if i < base.len() && (j == other.len() || common[i + 1][j] >= common[i][j + 1]) {
            lines.push((LineMark::Missing, base[i]));
            i += 1;
        } else {
            lines.push((LineMark::OnlyHere, other[j]));
            j += 1;
        }
    }
    Some(lines)
}

impl RunView {
    pub fn new(run: RunId, snippet: &str, command: &str, connections: &[String]) -> Self {
        Self {
            run,
            snippet: snippet.to_string(),
            command: command.to_string(),
            rows: connections
                .iter()
                .map(|connection| TargetRow {
                    connection: connection.clone(),
                    phase: RunPhase::Waiting,
                    expanded: false,
                })
                .collect(),
            comparing: false,
        }
    }

    pub fn groups(&self) -> Vec<OutputGroup<'_>> {
        let mut groups: Vec<OutputGroup<'_>> = Vec::new();
        for row in &self.rows {
            let RunPhase::Done(result) = &row.phase else {
                continue;
            };
            match groups.iter_mut().find(|group| same_output(group.result, result)) {
                Some(group) => group.connections.push(&row.connection),
                None => groups.push(OutputGroup { connections: vec![&row.connection], result }),
            }
        }
        groups.sort_by_key(|group| std::cmp::Reverse(group.connections.len()));
        groups
    }

    pub fn comparable(&self) -> bool {
        self.rows.iter().filter(|row| matches!(row.phase, RunPhase::Done(_))).count() > 1
    }

    pub fn without_output(&self) -> Vec<&str> {
        let rows = self.rows.iter().filter(|row| !matches!(row.phase, RunPhase::Done(_)));
        rows.map(|row| row.connection.as_str()).collect()
    }

    pub fn apply_outcome(&mut self, run: RunId, connection: &str, outcome: SnippetOutcome) {
        if run != self.run {
            return;
        }
        let Some(row) = self.rows.iter_mut().find(|row| row.connection == connection) else {
            return;
        };
        row.phase = match outcome {
            SnippetOutcome::Connecting => RunPhase::Connecting,
            SnippetOutcome::Started => RunPhase::Running,
            SnippetOutcome::Finished(result) => RunPhase::Done(result),
            SnippetOutcome::TimedOut => RunPhase::TimedOut,
            SnippetOutcome::Cancelled => RunPhase::Cancelled,
            SnippetOutcome::Unsupported(message) => RunPhase::Unsupported(message.to_string()),
            SnippetOutcome::ConnectFailed(message) => RunPhase::ConnectFailed(message.to_string()),
            SnippetOutcome::ConnectionLost => RunPhase::ConnectionLost,
            SnippetOutcome::Failed(message) => RunPhase::Failed(message.to_string()),
        };
        if matches!(&row.phase, RunPhase::Done(result) if result.status != Some(0)) {
            row.expanded = true;
        }
    }

    pub fn summary(&self) -> RunSummary {
        let mut summary = RunSummary::default();
        for row in &self.rows {
            match &row.phase {
                RunPhase::Waiting | RunPhase::Connecting | RunPhase::Running => summary.running += 1,
                RunPhase::Done(result) if result.status == Some(0) => summary.ok += 1,
                RunPhase::Unsupported(_) | RunPhase::Cancelled => summary.skipped += 1,
                RunPhase::Done(_)
                | RunPhase::TimedOut
                | RunPhase::ConnectFailed(_)
                | RunPhase::ConnectionLost
                | RunPhase::Failed(_) => summary.failed += 1,
            }
        }
        summary
    }

    pub fn finished(&self) -> bool {
        self.summary().running == 0
    }

    pub fn toggle(&mut self, connection: &str) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.connection == connection) {
            row.expanded = !row.expanded;
        }
    }

    pub fn copy_all(&self) -> String {
        let mut text = String::new();
        for row in &self.rows {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("== {} ({}) ==\n", row.connection, row.phase.status_text()));
            if let RunPhase::Done(result) = &row.phase {
                for stream in [&result.stdout, &result.stderr].into_iter().filter(|stream| !stream.is_empty()) {
                    text.push_str(stream);
                    if !stream.ends_with('\n') {
                        text.push('\n');
                    }
                }
            }
        }
        text
    }
}

#[derive(Debug, Default)]
pub struct SnippetsState {
    pub rows: Vec<Snippet>,
    pub search: String,
    pub selected: Option<String>,
    pub run: Option<RunView>,
    pub last_targets: HashMap<String, TargetChoice>,
}

impl SnippetsState {
    pub fn apply_list(&mut self, rows: Vec<Snippet>) {
        self.rows = rows;
        if self.selected.as_ref().is_some_and(|name| !self.rows.iter().any(|row| row.name == *name)) {
            self.selected = None;
        }
    }

    pub fn visible(&self) -> Vec<&Snippet> {
        let needle = self.search.trim().to_lowercase();
        let mut rows: Vec<&Snippet> = self
            .rows
            .iter()
            .filter(|snippet| {
                needle.is_empty()
                    || snippet.name.to_lowercase().contains(&needle)
                    || snippet.folder.to_lowercase().contains(&needle)
                    || snippet.command.to_lowercase().contains(&needle)
                    || snippet.tags.iter().any(|tag| tag.to_lowercase().contains(&needle))
            })
            .collect();
        rows.sort_by_cached_key(|snippet| {
            (snippet.folder.is_empty(), snippet.folder.to_lowercase(), snippet.name.to_lowercase())
        });
        rows
    }

    pub fn grouped(&self) -> Vec<(String, Vec<&Snippet>)> {
        let mut groups: Vec<(String, Vec<&Snippet>)> = Vec::new();
        for snippet in self.visible() {
            match groups.last_mut() {
                Some((folder, members)) if *folder == snippet.folder => members.push(snippet),
                _ => groups.push((snippet.folder.clone(), vec![snippet])),
            }
        }
        groups
    }

    pub fn choice_for(&self, snippet: &str) -> TargetChoice {
        self.last_targets.get(snippet).cloned().unwrap_or_default()
    }

    pub fn start_run(&mut self, run: RunView) {
        self.run = Some(run);
    }

    pub fn apply_outcome(&mut self, run: RunId, connection: &str, outcome: SnippetOutcome) {
        if let Some(view) = self.run.as_mut() {
            view.apply_outcome(run, connection, outcome);
        }
    }
}

#[cfg(test)]
mod tests;

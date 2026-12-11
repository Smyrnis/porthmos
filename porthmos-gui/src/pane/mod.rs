use porthmos_core::listing::SortSpec;
use porthmos_core::{Entry, VfsPath};

use crate::navigation::History;
use crate::panel::Panel;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Expected {
    Current,
    Anything,
    Typed,
    Folder(VfsPath),
}

#[derive(Debug, Clone)]
pub struct Pane {
    pub panel: Panel,
    pub scroll: f32,
    pub history: History,
    expected: Expected,
    recording: bool,
    listed: bool,
    reveal_cursor: bool,
    created: Option<VfsPath>,
}

impl Pane {
    pub fn new(path: VfsPath) -> Pane {
        Pane {
            panel: Panel::new(path, SortSpec::default(), false),
            scroll: 0.0,
            history: History::new(),
            expected: Expected::Current,
            recording: true,
            listed: false,
            reveal_cursor: false,
            created: None,
        }
    }

    pub fn awaiting_first_listing() -> Pane {
        Pane {
            panel: Panel::new(VfsPath::root(), SortSpec::default(), false),
            scroll: 0.0,
            history: History::new(),
            expected: Expected::Anything,
            recording: true,
            listed: false,
            reveal_cursor: false,
            created: None,
        }
    }

    pub fn reveal(&mut self, folder: &VfsPath, name: &str) {
        if self.panel.path() == folder {
            self.reveal_cursor = self.panel.focus_name(name);
        }
    }

    pub fn expect_created(&mut self, path: VfsPath) {
        self.created = Some(path);
    }

    fn focus_created(&mut self) {
        let Some(created) = &self.created else {
            return;
        };
        if created.parent().as_ref() != Some(self.panel.path()) {
            return;
        }
        if created.file_name().is_some_and(|name| self.panel.focus_name(&name.to_string_lossy())) {
            self.reveal_cursor = true;
            self.created = None;
        }
    }

    pub fn take_reveal_request(&mut self) -> bool {
        std::mem::take(&mut self.reveal_cursor)
    }

    pub fn is_listed(&self) -> bool {
        self.listed
    }

    pub fn expect_unrecorded(&mut self, path: Option<VfsPath>) {
        self.expect(path);
        self.recording = false;
    }

    pub fn expect(&mut self, path: Option<VfsPath>) {
        self.recording = true;
        self.expected = match path {
            Some(path) => Expected::Folder(path),
            None => Expected::Anything,
        };
    }

    pub fn expect_typed(&mut self) {
        self.recording = true;
        self.expected = Expected::Typed;
    }

    pub fn finish_typed(&mut self) {
        if self.expected == Expected::Typed {
            self.expected = Expected::Current;
        }
    }

    pub fn accept(&mut self, path: VfsPath, entries: Vec<Entry>) -> bool {
        let requested = match &self.expected {
            Expected::Anything | Expected::Typed => true,
            Expected::Folder(folder) => folder == &path,
            Expected::Current => false,
        };
        if !requested && &path != self.panel.path() {
            return false;
        }
        let navigating = matches!(self.expected, Expected::Folder(_) | Expected::Typed);
        if requested && self.expected != Expected::Typed {
            self.expected = Expected::Current;
        }
        if &path != self.panel.path() {
            self.scroll = 0.0;
            self.created = None;
            if requested && navigating && self.recording {
                self.history.visit(self.panel.path().clone());
            }
        }
        if requested {
            self.recording = true;
        }
        self.panel.replace_listing(path.clone(), entries);
        self.listed = true;
        self.focus_created();
        true
    }
}

#[cfg(test)]
mod tests;

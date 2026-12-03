use crate::geometry::SideWish;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Workspace {
    #[default]
    Files,
    Connections,
    Health,
    Logs,
    Keys,
    Snippets,
    Settings,
    Search,
}

impl Workspace {
    pub fn shows_files(self) -> bool {
        self == Workspace::Files
    }

    pub fn shows_tabs(self) -> bool {
        !matches!(self, Workspace::Connections | Workspace::Settings | Workspace::Search)
    }

    pub fn side_wish(self, wanted: bool) -> SideWish {
        match self {
            Workspace::Connections | Workspace::Health | Workspace::Settings => SideWish::Required,
            _ if wanted => SideWish::Shown,
            _ => SideWish::Hidden,
        }
    }
}

#[cfg(test)]
mod tests;

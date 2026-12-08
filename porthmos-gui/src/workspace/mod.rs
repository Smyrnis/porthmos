use porthmos_core::i18n::label as tr;

use crate::geometry::SideWish;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HealthSection {
    #[default]
    Overview,
    Services,
    Ports,
    Containers,
}

impl HealthSection {
    pub const ALL: [HealthSection; 4] =
        [HealthSection::Overview, HealthSection::Services, HealthSection::Ports, HealthSection::Containers];

    pub fn title(self) -> String {
        match self {
            HealthSection::Overview => tr("Overview"),
            HealthSection::Services => tr("Services"),
            HealthSection::Ports => tr("Ports"),
            HealthSection::Containers => tr("Containers"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Workspace {
    #[default]
    Files,
    Connections,
    Health(HealthSection),
    Logs,
    Keys,
    Snippets,
    Audit,
    Settings,
    Search,
}

impl Workspace {
    pub fn shows_files(self) -> bool {
        self == Workspace::Files
    }

    pub fn shows_tabs(self) -> bool {
        !matches!(self, Workspace::Audit | Workspace::Connections | Workspace::Settings | Workspace::Search)
    }

    pub fn side_wish(self, wanted: bool) -> SideWish {
        match self {
            Workspace::Connections | Workspace::Health(_) | Workspace::Settings => SideWish::Required,
            _ if wanted => SideWish::Shown,
            _ => SideWish::Hidden,
        }
    }
}

#[cfg(test)]
mod tests;

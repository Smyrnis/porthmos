use porthmos_core::i18n::label as tr;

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
    Tunnels,
    Health(HealthSection),
    Logs,
    Keys,
    Snippets,
    Transfers,
    Audit,
    Settings,
    Search,
    /// The page of a plugged-in feature, in the side-panel group its rail entry names.
    Feature(crate::features::FeatureId, crate::features::RailGroup),
}

impl Workspace {
    pub fn shows_files(self) -> bool {
        self == Workspace::Files
    }

    pub fn shows_bottom_panel(self) -> bool {
        !matches!(
            self,
            Workspace::Audit
                | Workspace::Connections
                | Workspace::Tunnels
                | Workspace::Transfers
                | Workspace::Settings
                | Workspace::Search
                | Workspace::Feature(..)
        )
    }
}

#[cfg(test)]
mod tests;

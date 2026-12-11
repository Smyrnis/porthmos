use iced::Color;
use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    Container, ContainerDetails, ContainerFilter, ContainerRef, ContainerStat, ContainerState, ContainerVerb,
    ContainersSnapshot, ContainersState as ContainersEvent, SessionId, arranged_containers, container_allows,
};

use crate::docker_view::DockerPane;
use crate::theme::Palette;
use crate::view::text_fit::fit;

pub const NAME_CELLS: usize = 28;
pub const IMAGE_CELLS: usize = 28;
pub const STATUS_CELLS: usize = 26;
const PORTS_CELLS: usize = 200;

type Details = Result<Box<ContainerDetails>, String>;

#[derive(Debug)]
pub struct ContainersState {
    pub session: Option<SessionId>,
    pub started: Option<SessionId>,
    pub state: Option<ContainersEvent>,
    pub filter: String,
    pub status: ContainerFilter,
    pub selected: Option<ContainerRef>,
    pub docker: DockerPane,
    pub stats: Vec<ContainerStat>,
    details: Option<Details>,
    kept: Option<Box<ContainersSnapshot>>,
}

impl Default for ContainersState {
    fn default() -> Self {
        Self {
            session: None,
            started: None,
            state: None,
            filter: String::new(),
            status: ContainerFilter::All,
            selected: None,
            docker: DockerPane::default(),
            stats: Vec::new(),
            details: None,
            kept: None,
        }
    }
}

impl ContainersState {
    pub fn begin(&mut self, session: SessionId) {
        self.clear();
        self.session = Some(session);
        self.docker.begin(session);
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.state = None;
        self.kept = None;
        self.docker.forget();
        self.stats.clear();
        self.deselect();
    }

    fn deselect(&mut self) {
        self.selected = None;
        self.details = None;
    }

    pub fn apply(&mut self, session: SessionId, state: ContainersEvent) -> Option<ContainerRef> {
        if self.session != Some(session) {
            return None;
        }
        if let Some(ContainersEvent::Snapshot(snapshot)) = self.state.take() {
            self.kept = Some(snapshot);
        }
        if !matches!(state, ContainersEvent::Failing(_)) {
            self.kept = None;
        }
        let mut again = None;
        if let ContainersEvent::Snapshot(snapshot) = &state {
            match &self.selected {
                Some(selected) if snapshot.containers.iter().any(|container| &container.id == selected) => {
                    again = Some(selected.clone());
                }
                _ => self.deselect(),
            }
        }
        self.state = Some(state);
        again
    }

    pub fn snapshot(&self) -> Option<&ContainersSnapshot> {
        match &self.state {
            Some(ContainersEvent::Snapshot(snapshot)) => Some(snapshot),
            Some(ContainersEvent::Failing(_)) => self.kept.as_deref(),
            _ => None,
        }
    }

    pub fn failing(&self) -> bool {
        matches!(self.state, Some(ContainersEvent::Failing(_)))
    }

    pub fn select(&mut self, container: ContainerRef) -> Option<ContainerRef> {
        let again = self.selected.as_ref() == Some(&container);
        self.deselect();
        if again {
            return None;
        }
        self.selected = Some(container.clone());
        Some(container)
    }

    pub fn selected_container(&self) -> Option<&Container> {
        let selected = self.selected.as_ref()?;
        self.snapshot()?.containers.iter().find(|container| &container.id == selected)
    }

    pub fn details_arrived(&mut self, session: SessionId, container: ContainerRef, details: Details) {
        if self.session == Some(session) && self.selected == Some(container) {
            self.details = Some(details);
        }
    }

    pub fn shown_details(&self) -> Option<&Details> {
        self.details.as_ref()
    }
}

pub fn shown_containers<'a>(state: &ContainersState, snapshot: &'a ContainersSnapshot) -> Vec<&'a Container> {
    arranged_containers(&snapshot.containers, &state.filter, state.status)
}

pub fn state_text(state: ContainerState) -> String {
    let key = match state {
        ContainerState::Running => "running",
        ContainerState::Paused => "paused",
        ContainerState::Restarting => "restarting",
        ContainerState::Created => "created",
        ContainerState::Exited => "exited",
        ContainerState::Dead => "dead",
        ContainerState::Removing => "removing",
        ContainerState::Other => "other",
    };
    i18n::text(&format!("gui.containers.state_{key}"))
}

pub fn row_cells(container: &Container) -> [String; 5] {
    [
        fit(&container.name, NAME_CELLS),
        fit(&container.image, IMAGE_CELLS),
        state_text(container.state),
        fit(&container.status, STATUS_CELLS),
        fit(&container.ports, PORTS_CELLS),
    ]
}

pub fn stat_of<'a>(state: &'a ContainersState, container: &Container) -> Option<&'a ContainerStat> {
    state.stats.iter().find(|stat| stat.id == container.id).filter(|_| container.state.is_live())
}

pub fn stat_cells(state: &ContainersState, container: &Container) -> [String; 2] {
    stat_of(state, container).map_or_else(Default::default, |stat| [stat.cpu.clone(), stat.memory.clone()])
}

pub fn stat_lines(stat: &ContainerStat) -> [(String, String); 2] {
    let memory = format!("{} / {} ({})", stat.memory, stat.memory_limit, stat.memory_share);
    [(tr("CPU"), stat.cpu.clone()), (tr("Memory"), memory)]
}

pub fn row_color(container: &Container, selected: bool, dimmed: bool, palette: &Palette) -> Color {
    if dimmed {
        palette.fg_dim
    } else if selected {
        palette.fg_focus
    } else if container.state.is_live() {
        palette.fg
    } else {
        palette.fg_muted
    }
}

pub fn detail_placeholder(state: &ContainersState) -> String {
    let key = if state.failing() { "retry_first" } else { "reading_details" };
    i18n::text(&format!("gui.containers.{key}"))
}

pub fn detail_lines(details: &ContainerDetails) -> Vec<(String, String)> {
    let ran = !details.state.is_live() && details.state != ContainerState::Created;
    let exit = match (ran, details.exit_code) {
        (true, Some(code)) => code.to_string(),
        _ => String::new(),
    };
    let compose = [&details.project, &details.service].into_iter().flatten().cloned().collect::<Vec<_>>().join(" / ");
    [
        ("image", details.image.clone()),
        ("created", details.created.clone()),
        ("state", state_text(details.state)),
        ("exit_code", exit),
        ("restart_policy", details.restart_policy.clone()),
        ("command", details.command.clone()),
        ("ports", details.ports.join(", ")),
        ("mounts", details.mounts.join(", ")),
        ("networks", details.networks.join(", ")),
        ("compose", compose),
        ("env_names", details.env_names.join(", ")),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(key, value)| (i18n::text(&format!("gui.containers.detail_{key}")), value))
    .collect()
}

pub fn logs_blocked(state: &ContainersState) -> Option<String> {
    selection_blocked(state, |_| true)
}

pub fn shell_blocked(state: &ContainersState) -> Option<String> {
    selection_blocked(state, |current| current == ContainerState::Running)
}

fn selection_blocked(state: &ContainersState, allowed: impl Fn(ContainerState) -> bool) -> Option<String> {
    let key = if state.failing() {
        "retry_first"
    } else {
        match state.selected_container() {
            None => "select_first",
            Some(container) if allowed(container.state) => return None,
            Some(_) => "not_now",
        }
    };
    Some(i18n::text(&format!("gui.containers.{key}")))
}

pub fn action_blocked(state: &ContainersState, verb: ContainerVerb) -> Option<String> {
    selection_blocked(state, |current| container_allows(current, verb))
}

#[cfg(test)]
pub(crate) mod tests;

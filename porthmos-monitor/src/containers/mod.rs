use crate::{Privilege, SudoProblem, ports::contains_ignoring_case};

mod parse;
mod resources;
mod script;
mod stats;

pub use parse::{parse_containers, parse_inspect};
pub use resources::{
    DockerTask, MAX_RESOURCES, Resource, ResourceDetail, ResourceDetails, ResourceKind, ResourceList, ResourceRef,
    ResourceVerb, compose_file, docker_task_command, parse_resource_inspect, parse_resources, resource_allows,
    resource_command, resource_inspect_command, resources_command,
};
pub use script::{SudoFallback, container_command, containers_command, in_container, inspect_command, shell_command};
pub use stats::{ContainerStat, parse_stats, stats_command};

pub const MAX_CONTAINERS: usize = 1000;
const MAX_REF_CHARS: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContainerRef(String);

impl ContainerRef {
    pub fn new(text: &str) -> Option<Self> {
        let valid = text.len() <= MAX_REF_CHARS
            && text.bytes().next().is_some_and(|first| first.is_ascii_alphanumeric())
            && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte));
        valid.then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerState {
    Running,
    Paused,
    Restarting,
    Created,
    Exited,
    Dead,
    Removing,
    Other,
}

impl ContainerState {
    fn from_text(text: &str) -> Self {
        match text {
            "running" => Self::Running,
            "paused" => Self::Paused,
            "restarting" => Self::Restarting,
            "created" => Self::Created,
            "exited" => Self::Exited,
            "dead" => Self::Dead,
            "removing" => Self::Removing,
            _ => Self::Other,
        }
    }

    pub fn is_live(self) -> bool {
        matches!(self, Self::Running | Self::Paused | Self::Restarting)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    pub id: ContainerRef,
    pub name: String,
    pub image: String,
    pub state: ContainerState,
    pub status: String,
    pub ports: String,
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainersSnapshot {
    pub containers: Vec<Container>,
    pub privilege: Privilege,
}

#[derive(Debug)]
pub enum ParsedContainers {
    Linux(Box<ContainersSnapshot>),
    NoDocker,
    NotRunning,
    NoAccess(Option<SudoProblem>),
    Unsupported { os: String },
    Garbled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerDetails {
    pub image: String,
    pub created: String,
    pub state: ContainerState,
    pub exit_code: Option<i64>,
    pub restart_policy: String,
    pub command: String,
    pub ports: Vec<String>,
    pub mounts: Vec<String>,
    pub networks: Vec<String>,
    pub project: Option<String>,
    pub service: Option<String>,
    pub env_names: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerProblem {
    NoDocker,
    NotRunning,
    NoAccess,
    NoSuchContainer,
}

pub fn docker_problem(text: &str) -> Option<DockerProblem> {
    let text = text.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["permission denied"]) {
        Some(DockerProblem::NoAccess)
    } else if has(&["no such container", "no such object"]) {
        Some(DockerProblem::NoSuchContainer)
    } else if has(&["docker: not found", "docker: command not found"]) {
        Some(DockerProblem::NoDocker)
    } else if has(&["cannot connect", "failed to connect", "is the docker daemon running"]) {
        Some(DockerProblem::NotRunning)
    } else {
        None
    }
}

#[derive(Debug)]
pub enum ParsedInspect {
    Found(Box<ContainerDetails>),
    Problem(DockerProblem),
    Unsupported,
    Garbled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerFilter {
    All,
    Running,
    Stopped,
}

pub fn arranged_containers<'a>(all: &'a [Container], text: &str, filter: ContainerFilter) -> Vec<&'a Container> {
    let needle = text.trim().to_lowercase();
    let mut shown: Vec<&Container> = all
        .iter()
        .filter(|container| match filter {
            ContainerFilter::All => true,
            ContainerFilter::Running => container.state.is_live(),
            ContainerFilter::Stopped => !container.state.is_live(),
        })
        .filter(|container| {
            needle.is_empty()
                || contains_ignoring_case(&container.name, &needle)
                || contains_ignoring_case(&container.image, &needle)
        })
        .collect();
    shown.sort_by_cached_key(|container| (!container.state.is_live(), container.name.to_lowercase()));
    shown
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerVerb {
    Start,
    Stop,
    Restart,
    Remove,
}

pub fn container_allows(state: ContainerState, verb: ContainerVerb) -> bool {
    use ContainerState::{Created, Dead, Exited, Paused, Restarting, Running};
    match verb {
        ContainerVerb::Start => matches!(state, Created | Exited),
        ContainerVerb::Stop => matches!(state, Running | Paused | Restarting),
        ContainerVerb::Restart => matches!(state, Running | Restarting),
        ContainerVerb::Remove => matches!(state, Created | Exited | Dead),
    }
}

#[cfg(test)]
mod tests;

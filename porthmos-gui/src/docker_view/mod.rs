use porthmos_core::i18n;
use porthmos_core::i18n::label as tr;
use porthmos_core::{
    DockerTask, Resource, ResourceDetail, ResourceDetails, ResourceKind, ResourceList, ResourceRef, ResourceVerb,
    SessionId, compose_file, resource_allows, size_text,
};

type Details = Result<ResourceDetails, String>;

#[derive(Debug, Default)]
pub struct DockerPane {
    pub kind: Option<ResourceKind>,
    session: Option<SessionId>,
    list: Option<Result<Box<ResourceList>, String>>,
    pub selected: Option<ResourceRef>,
    details: Option<Details>,
}

impl DockerPane {
    pub fn choose(&mut self, kind: Option<ResourceKind>) {
        if self.kind != kind {
            self.kind = kind;
            self.forget();
        }
    }

    pub fn begin(&mut self, session: SessionId) {
        self.session = Some(session);
        self.forget();
    }

    pub fn forget(&mut self) {
        self.list = None;
        self.selected = None;
        self.details = None;
    }

    pub fn apply(
        &mut self, session: SessionId, kind: ResourceKind, list: Result<Box<ResourceList>, String>,
    ) -> Option<ResourceRef> {
        if self.session != Some(session) || self.kind != Some(kind) {
            return None;
        }
        let still_there = list
            .as_ref()
            .ok()
            .is_some_and(|list| list.rows.iter().any(|row| Some(&row.reference) == self.selected.as_ref()));
        if !still_there {
            self.selected = None;
        }
        self.details = None;
        self.list = Some(list);
        self.selected.clone()
    }

    pub fn list(&self) -> Option<&Result<Box<ResourceList>, String>> {
        self.list.as_ref()
    }

    pub fn select(&mut self, reference: ResourceRef) -> Option<ResourceRef> {
        let again = self.selected.as_ref() == Some(&reference);
        self.details = None;
        self.selected = (!again).then_some(reference);
        self.selected.clone()
    }

    pub fn selected_resource(&self) -> Option<&Resource> {
        let selected = self.selected.as_ref()?;
        self.list.as_ref()?.as_ref().ok()?.rows.iter().find(|row| &row.reference == selected)
    }

    pub fn details_arrived(
        &mut self, session: SessionId, kind: ResourceKind, reference: &ResourceRef, details: Details,
    ) {
        if self.session == Some(session) && self.kind == Some(kind) && self.selected.as_ref() == Some(reference) {
            self.details = Some(details);
        }
    }

    pub fn details(&self) -> Option<&Details> {
        self.details.as_ref()
    }

    pub fn blocked(&self, verb: ResourceVerb) -> Option<String> {
        let key = match (self.kind, self.selected_resource()) {
            (Some(kind), Some(resource)) if resource_allows(kind, resource, verb) => return None,
            (Some(_), Some(_)) if verb == ResourceVerb::Pull => "untagged",
            (Some(_), Some(resource)) if !resource.used_by.is_empty() => "in_use",
            (Some(_), Some(_)) => "builtin",
            _ => "select_first",
        };
        Some(i18n::text(&format!("gui.docker.{key}")))
    }

    pub fn shown<'a>(&self, list: &'a ResourceList, filter: &str) -> Vec<&'a Resource> {
        let needle = filter.trim().to_lowercase();
        list.rows.iter().filter(|row| row.name.to_lowercase().contains(&needle)).collect()
    }
}

pub fn headings(kind: ResourceKind) -> Vec<String> {
    match kind {
        ResourceKind::Images => vec![tr("Image"), tr("Size"), tr("Created"), tr("Used by")],
        ResourceKind::Volumes => vec![tr("Name"), tr("Driver"), tr("Used by")],
        ResourceKind::Networks => vec![tr("Name"), tr("Driver"), tr("Scope"), tr("Used by")],
        ResourceKind::Projects => vec![tr("Project"), tr("Running"), tr("Services")],
    }
}

pub fn cells(kind: ResourceKind, resource: &Resource) -> Vec<String> {
    let mut cells = vec![resource.name.clone()];
    cells.extend(resource.columns.iter().cloned());
    cells.resize(headings(kind).len(), String::new());
    if kind != ResourceKind::Projects
        && let Some(last) = cells.last_mut()
    {
        *last = resource.used_by.join(", ");
    }
    cells
}

pub fn verbs(kind: ResourceKind) -> &'static [ResourceVerb] {
    match kind {
        ResourceKind::Projects => {
            &[ResourceVerb::Up, ResourceVerb::Start, ResourceVerb::Stop, ResourceVerb::Restart, ResourceVerb::Down]
        }
        ResourceKind::Images => &[ResourceVerb::Pull, ResourceVerb::Remove],
        ResourceKind::Volumes | ResourceKind::Networks => &[ResourceVerb::Remove],
    }
}

pub fn verb_text(verb: ResourceVerb) -> String {
    match verb {
        ResourceVerb::Remove => tr("Remove"),
        ResourceVerb::Start => tr("Start"),
        ResourceVerb::Stop => tr("Stop"),
        ResourceVerb::Restart => tr("Restart"),
        ResourceVerb::Down => tr("Take down"),
        ResourceVerb::Up => tr("Bring up"),
        ResourceVerb::Pull => tr("Pull"),
    }
}

pub fn question(kind: ResourceKind, verb: ResourceVerb, name: &str) -> String {
    let key = match (kind, verb) {
        (ResourceKind::Images, ResourceVerb::Pull) => "pull_image",
        (ResourceKind::Images, _) => "remove_image",
        (ResourceKind::Volumes, _) => "remove_volume",
        (ResourceKind::Networks, _) => "remove_network",
        (ResourceKind::Projects, ResourceVerb::Up) => "up_project",
        (ResourceKind::Projects, ResourceVerb::Start) => "start_project",
        (ResourceKind::Projects, ResourceVerb::Stop) => "stop_project",
        (ResourceKind::Projects, ResourceVerb::Restart) => "restart_project",
        (ResourceKind::Projects, _) => "down_project",
    };
    i18n::text_with(&format!("gui.docker.{key}"), &[("name", name)])
}

pub fn prompt(kind: ResourceKind) -> String {
    i18n::text(match kind {
        ResourceKind::Images => "gui.docker.image_prompt",
        _ => "gui.docker.file_prompt",
    })
}

pub fn input_task(kind: ResourceKind, text: &str) -> Result<DockerTask, String> {
    let (task, problem) = match kind {
        ResourceKind::Images => (ResourceRef::new(text.trim()).map(DockerTask::Pull), "gui.docker.bad_image"),
        _ => (compose_file(text), "gui.docker.bad_file"),
    };
    task.ok_or_else(|| i18n::text(problem))
}

pub fn detail_lines(resource: &Resource, details: &ResourceDetails) -> Vec<(String, String)> {
    let named = |key: &str| i18n::text(&format!("gui.docker.detail_{key}"));
    let mut lines: Vec<(String, String)> = details
        .iter()
        .map(|(detail, value)| {
            let key = match detail {
                ResourceDetail::Tags => "tags",
                ResourceDetail::Created => "created",
                ResourceDetail::Size => "size",
                ResourceDetail::Platform => "platform",
                ResourceDetail::Command => "command",
                ResourceDetail::EnvNames => "env_names",
                ResourceDetail::Driver => "driver",
                ResourceDetail::Mountpoint => "mountpoint",
                ResourceDetail::Scope => "scope",
                ResourceDetail::Internal => "internal",
                ResourceDetail::Subnet => "subnet",
                ResourceDetail::Gateway => "gateway",
            };
            let value = match detail {
                ResourceDetail::Size => value.parse().map(size_text).unwrap_or_else(|_| value.clone()),
                _ => value.clone(),
            };
            (named(key), value)
        })
        .collect();
    if !resource.used_by.is_empty() {
        lines.push((named("containers"), resource.used_by.join(", ")));
    }
    lines
}

#[cfg(test)]
mod tests;

use iced::Color;
use porthmos_core::i18n;
use porthmos_core::{
    ActiveState, BootState, ServiceVerb, ServicesSnapshot, ServicesState as ServicesEvent, SessionId, StatusFilter,
    Unit, UnitName, arranged_units, verb_allowed,
};

use crate::theme::Palette;

const MISSING: &str = "\u{2014}";

#[cfg(test)]
pub const ALL_VERBS: [ServiceVerb; 6] = [
    ServiceVerb::Start,
    ServiceVerb::Stop,
    ServiceVerb::Restart,
    ServiceVerb::Reload,
    ServiceVerb::Enable,
    ServiceVerb::Disable,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Failed,
    Running,
    StoppedAtBoot,
    StoppedOffBoot,
}

pub fn group_of(unit: &Unit) -> Group {
    if unit.active == ActiveState::Failed {
        Group::Failed
    } else if unit.sub == "running" {
        Group::Running
    } else if unit.boot == Some(BootState::Enabled) {
        Group::StoppedAtBoot
    } else {
        Group::StoppedOffBoot
    }
}

pub fn grouped<'a>(units: Vec<&'a Unit>) -> Vec<(Group, Vec<&'a Unit>)> {
    let mut groups: Vec<(Group, Vec<&Unit>)> = Vec::new();
    for group in [Group::Failed, Group::Running, Group::StoppedAtBoot, Group::StoppedOffBoot] {
        let members: Vec<&Unit> = units.iter().copied().filter(|unit| group_of(unit) == group).collect();
        if !members.is_empty() {
            groups.push((group, members));
        }
    }
    groups
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub all: usize,
    pub running: usize,
    pub stopped: usize,
    pub failed: usize,
}

pub fn counts(snapshot: &ServicesSnapshot) -> Counts {
    let in_group = |wanted: fn(Group) -> bool| snapshot.units.iter().filter(|unit| wanted(group_of(unit))).count();
    Counts {
        all: snapshot.units.len(),
        running: in_group(|group| group == Group::Running),
        stopped: in_group(|group| matches!(group, Group::StoppedAtBoot | Group::StoppedOffBoot)),
        failed: in_group(|group| group == Group::Failed),
    }
}

pub fn state_text(unit: &Unit) -> String {
    let (glyph, key) = match group_of(unit) {
        Group::Failed => ("\u{2715}", "gui.services.state_failed"),
        Group::Running => ("\u{25cf}", "gui.services.state_running"),
        Group::StoppedAtBoot | Group::StoppedOffBoot => ("\u{25cb}", "gui.services.state_stopped"),
    };
    format!("{glyph} {}", i18n::text(key))
}

pub fn state_color(unit: &Unit, palette: &Palette) -> Color {
    match group_of(unit) {
        Group::Failed => palette.err,
        Group::Running => palette.ok,
        Group::StoppedAtBoot | Group::StoppedOffBoot => palette.fg_dim,
    }
}

pub fn init_script(init: porthmos_core::InitSystem, name: &str) -> Option<String> {
    use porthmos_core::InitSystem;
    match init {
        InitSystem::SysV | InitSystem::OpenRc | InitSystem::Procd => Some(format!("/etc/init.d/{name}")),
        InitSystem::Runit => Some(format!("/etc/sv/{name}")),
        InitSystem::Systemd => None,
    }
}

pub fn selected_after(state: &ServicesState, snapshot: &ServicesSnapshot, step: isize) -> Option<String> {
    let order: Vec<&Unit> = grouped(shown_units(state, snapshot)).into_iter().flat_map(|(_, units)| units).collect();
    if order.is_empty() {
        return None;
    }
    let at = state.selected.as_deref().and_then(|name| order.iter().position(|unit| unit.name == name));
    let next = match at {
        None => 0,
        Some(at) => (at as isize + step).clamp(0, order.len() as isize - 1) as usize,
    };
    Some(order[next].name.clone())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionState {
    NoSelection,
    NotAvailable,
    Allowed,
}

#[derive(Debug)]
pub struct ServicesState {
    pub session: Option<SessionId>,
    pub started: Option<SessionId>,
    pub state: Option<ServicesEvent>,
    pub filter: String,
    pub status: StatusFilter,
    pub selected: Option<String>,
    pub status_text: Option<(String, String)>,
    status_pending: bool,
    kept: Option<Box<ServicesSnapshot>>,
}

impl Default for ServicesState {
    fn default() -> Self {
        Self {
            session: None,
            started: None,
            state: None,
            filter: String::new(),
            status: StatusFilter::All,
            selected: None,
            status_text: None,
            status_pending: false,
            kept: None,
        }
    }
}

impl ServicesState {
    pub fn begin(&mut self, session: SessionId) {
        self.clear();
        self.session = Some(session);
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.state = None;
        self.kept = None;
        self.selected = None;
        self.status_text = None;
        self.status_pending = false;
    }

    pub fn apply(&mut self, session: SessionId, state: ServicesEvent) {
        if self.session != Some(session) {
            return;
        }
        if let Some(ServicesEvent::Snapshot(snapshot)) = self.state.take() {
            self.kept = Some(snapshot);
        }
        if !matches!(state, ServicesEvent::Failing(_)) {
            self.kept = None;
        }
        if !matches!(state, ServicesEvent::Snapshot(_)) && std::mem::take(&mut self.status_pending) {
            self.status_text = None;
        }
        if let (Some(name), ServicesEvent::Snapshot(snapshot)) = (&self.selected, &state)
            && !snapshot.units.iter().any(|unit| &unit.name == name)
        {
            self.selected = None;
            self.status_text = None;
        }
        self.state = Some(state);
    }

    pub fn snapshot(&self) -> Option<&ServicesSnapshot> {
        match &self.state {
            Some(ServicesEvent::Snapshot(snapshot)) => Some(snapshot),
            Some(ServicesEvent::Failing(_)) => self.kept.as_deref(),
            _ => None,
        }
    }

    pub fn failing(&self) -> bool {
        matches!(self.state, Some(ServicesEvent::Failing(_)))
    }

    pub fn select(&mut self, name: String) {
        self.status_text = None;
        self.status_pending = false;
        self.selected = if self.selected.as_ref() == Some(&name) { None } else { Some(name) };
    }

    pub fn status_requested(&mut self, unit: &str) {
        self.status_text = Some((unit.to_string(), i18n::text("gui.services.reading_status")));
        self.status_pending = true;
    }

    pub fn status_arrived(&mut self, session: SessionId, unit: &str, text: String) {
        if self.session == Some(session) && self.selected.as_deref() == Some(unit) {
            self.status_text = Some((unit.to_string(), text));
            self.status_pending = false;
        }
    }
}

pub fn shown_units<'a>(state: &ServicesState, snapshot: &'a ServicesSnapshot) -> Vec<&'a Unit> {
    arranged_units(&snapshot.units, &state.filter, state.status)
}

fn selected_unit<'a>(snapshot: &'a ServicesSnapshot, selected: Option<&str>) -> Option<&'a Unit> {
    let name = selected?;
    snapshot.units.iter().find(|unit| unit.name == name)
}

fn name_is_safe(snapshot: &ServicesSnapshot, unit: &Unit) -> bool {
    UnitName::for_init(snapshot.init, &unit.name).is_some()
}

pub fn action_state(snapshot: &ServicesSnapshot, selected: Option<&str>, verb: ServiceVerb) -> ActionState {
    match selected_unit(snapshot, selected) {
        None => ActionState::NoSelection,
        Some(unit) if name_is_safe(snapshot, unit) && verb_allowed(unit, verb) && fits_state(unit, verb) => {
            ActionState::Allowed
        }
        Some(_) => ActionState::NotAvailable,
    }
}

fn fits_state(unit: &Unit, verb: ServiceVerb) -> bool {
    let running = unit.sub == "running";
    match verb {
        ServiceVerb::Start => !running,
        ServiceVerb::Stop | ServiceVerb::Reload => running,
        _ => true,
    }
}

pub fn status_allowed(snapshot: &ServicesSnapshot, selected: Option<&str>) -> bool {
    selected_unit(snapshot, selected).is_some_and(|unit| name_is_safe(snapshot, unit))
}

pub fn status_reason(snapshot: &ServicesSnapshot, selected: Option<&str>) -> Option<String> {
    let key = match selected_unit(snapshot, selected) {
        _ if status_allowed(snapshot, selected) => return None,
        None => "select_first",
        Some(_) => "unsafe_name",
    };
    Some(i18n::text(&format!("gui.services.{key}")))
}

pub fn unavailable_reason(snapshot: &ServicesSnapshot, selected: Option<&str>, verb: ServiceVerb) -> Option<String> {
    let key = match (selected_unit(snapshot, selected), action_state(snapshot, selected, verb)) {
        (_, ActionState::Allowed) => return None,
        (None, _) => "select_first",
        (Some(unit), _) if !name_is_safe(snapshot, unit) => "unsafe_name",
        (Some(unit), _) if unit.boot == Some(BootState::Masked) || unit.load == "masked" => "masked",
        (Some(unit), _) if unit.load != "loaded" => "not_loaded",
        (Some(unit), _) if verb == ServiceVerb::Start && unit.sub == "running" => "already_running",
        (Some(unit), _) if verb == ServiceVerb::Stop && unit.sub != "running" => "not_running",
        (Some(unit), _) if verb == ServiceVerb::Reload && unit.sub != "running" => "not_running",
        _ => "no_boot_change",
    };
    Some(i18n::text(&format!("gui.services.{key}")))
}

pub fn verb_blocked(state: &ServicesState, snapshot: &ServicesSnapshot, verb: ServiceVerb) -> Option<String> {
    if state.failing() {
        return Some(i18n::text("gui.services.retry_first"));
    }
    unavailable_reason(snapshot, state.selected.as_deref(), verb)
}

pub fn status_blocked(state: &ServicesState, snapshot: &ServicesSnapshot) -> Option<String> {
    if state.failing() {
        return Some(i18n::text("gui.services.retry_first"));
    }
    status_reason(snapshot, state.selected.as_deref())
}

pub fn active_text(state: ActiveState) -> String {
    let key = match state {
        ActiveState::Active => "active",
        ActiveState::Inactive => "inactive",
        ActiveState::Failed => "failed",
        ActiveState::Activating => "activating",
        ActiveState::Deactivating => "deactivating",
        ActiveState::Other => return MISSING.to_string(),
    };
    i18n::text(&format!("gui.services.active_{key}"))
}

pub fn boot_text(state: Option<BootState>) -> String {
    let key = match state {
        Some(BootState::Enabled) => "enabled",
        Some(BootState::Disabled) => "disabled",
        Some(BootState::Static) => "static",
        Some(BootState::Masked) => "masked",
        Some(BootState::Alias) => "alias",
        Some(BootState::Indirect) => "indirect",
        Some(BootState::Generated) => "generated",
        Some(BootState::Other) | None => return MISSING.to_string(),
    };
    i18n::text(&format!("gui.services.boot_{key}"))
}

#[cfg(test)]
pub(crate) mod tests;

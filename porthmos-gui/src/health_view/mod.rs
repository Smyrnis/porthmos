use std::{collections::VecDeque, time::Instant};

use porthmos_core::i18n;
use porthmos_core::{
    Disk, HealthProcess, HealthSnapshot, Interface, Memory, MonitorState, PROCESS_ACTION_MAX_AGE, ProcessSort,
    SessionId, may_signal,
};

const UNKNOWN: &str = "\u{2026}";
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const FINE_PERCENT_BELOW: f32 = 10.0;
pub const HISTORY: usize = 60;
const LOOPBACK: &str = "lo";

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub at: Instant,
    pub cpu: Option<f32>,
    pub load: Option<f32>,
    pub network: Option<u64>,
}

pub fn sample(snapshot: &HealthSnapshot, at: Instant) -> Sample {
    let network = snapshot
        .interfaces
        .iter()
        .filter(|interface| interface.name != LOOPBACK)
        .filter_map(|interface| Some(interface.rx_per_second?.saturating_add(interface.tx_per_second?)))
        .reduce(u64::saturating_add);
    Sample {
        at,
        cpu: snapshot.cpu.percent.map(|percent| (percent / 100.0).clamp(0.0, 1.0)),
        load: snapshot
            .load
            .zip(snapshot.cpu.cores)
            .map(|(load, cores)| (load.one / cores.max(1) as f32).clamp(0.0, 1.0)),
        network,
    }
}

#[derive(Debug, Default)]
pub struct HealthState {
    kept: Option<Box<HealthSnapshot>>,
    pub chosen: Option<SessionId>,
    pub session: Option<SessionId>,
    pub started: Option<SessionId>,
    pub state: Option<MonitorState>,
    arrived: Option<Instant>,
    pub sort: ProcessSort,
    pub filter: String,
    pub selected: Option<u32>,
    pub history: VecDeque<Sample>,
    pub show_empty_mounts: bool,
    pub show_idle: bool,
    pub show_kernel: bool,
}

impl HealthState {
    pub fn begin(&mut self, session: SessionId) {
        self.clear();
        self.session = Some(session);
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.state = None;
        self.arrived = None;
        self.kept = None;
        self.selected = None;
        self.history.clear();
    }

    pub fn apply(&mut self, session: SessionId, state: MonitorState) {
        if self.session != Some(session) {
            return;
        }
        if let (Some(pid), MonitorState::Snapshot(snapshot)) = (self.selected, &state)
            && !snapshot.processes.iter().any(|process| process.pid == pid)
        {
            self.selected = None;
        }
        if let Some(MonitorState::Snapshot(snapshot)) = self.state.take() {
            self.kept = Some(snapshot);
        }
        if !matches!(state, MonitorState::Failing(_)) {
            self.kept = None;
        }
        if let MonitorState::Snapshot(snapshot) = &state {
            let now = Instant::now();
            self.arrived = Some(now);
            if self.history.len() == HISTORY {
                self.history.pop_front();
            }
            self.history.push_back(sample(snapshot, now));
        }
        self.state = Some(state);
    }

    pub fn forget(&mut self, session: SessionId, pid: u32) {
        if self.session != Some(session) {
            return;
        }
        if let Some(MonitorState::Snapshot(snapshot)) = &mut self.state {
            snapshot.processes.retain(|process| process.pid != pid);
        }
        if self.selected == Some(pid) {
            self.selected = None;
        }
    }

    pub fn snapshot(&self) -> Option<&HealthSnapshot> {
        match &self.state {
            Some(MonitorState::Snapshot(snapshot)) => Some(snapshot),
            Some(MonitorState::Failing(_)) => self.kept.as_deref(),
            _ => None,
        }
    }

    pub fn list_is_old(&self, now: Instant) -> bool {
        self.arrived.is_some_and(|arrived| now.saturating_duration_since(arrived) > PROCESS_ACTION_MAX_AGE)
    }

    pub fn failing(&self) -> bool {
        matches!(self.state, Some(MonitorState::Failing(_)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    EmptyMounts,
    IdleInterfaces,
    KernelThreads,
}

impl HealthState {
    pub fn toggle(&mut self, reveal: Reveal) {
        let flag = match reveal {
            Reveal::EmptyMounts => &mut self.show_empty_mounts,
            Reveal::IdleInterfaces => &mut self.show_idle,
            Reveal::KernelThreads => &mut self.show_kernel,
        };
        *flag = !*flag;
    }
}

pub const DISK_ALERT: f32 = 0.9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    DiskFull { mount: String, used: u64, total: u64 },
    FailedServices(usize),
}

pub fn warnings(snapshot: &HealthSnapshot, failed_services: usize) -> Vec<Warning> {
    let mut found: Vec<Warning> = snapshot
        .disks
        .iter()
        .filter(|disk| disk.total > 0 && fraction(disk.used, disk.total) >= DISK_ALERT)
        .map(|disk| Warning::DiskFull { mount: disk.mount.clone(), used: disk.used, total: disk.total })
        .collect();
    if failed_services > 0 {
        found.push(Warning::FailedServices(failed_services));
    }
    found
}

pub fn is_kernel_thread(process: &HealthProcess) -> bool {
    let name = process.command.trim();
    name.starts_with('[') && name.ends_with(']')
}

pub fn disks_shown(disks: &[Disk], all: bool) -> (Vec<&Disk>, usize) {
    let hidden = disks.iter().filter(|disk| disk.total == 0).count();
    let shown = disks.iter().filter(|disk| all || disk.total > 0).collect();
    (shown, if all { 0 } else { hidden })
}

pub fn is_idle(interface: &Interface) -> bool {
    interface.rx_per_second.unwrap_or(0) == 0 && interface.tx_per_second.unwrap_or(0) == 0
}

pub fn interfaces_shown(interfaces: &[Interface], all: bool) -> (Vec<&Interface>, usize) {
    let idle = interfaces.iter().filter(|interface| is_idle(interface)).count();
    let shown = interfaces.iter().filter(|interface| all || !is_idle(interface)).collect();
    (shown, if all { 0 } else { idle })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionState {
    NoSelection,
    NeedsRoot,
    Allowed,
}

pub fn action_state(snapshot: &HealthSnapshot, selected: Option<u32>) -> ActionState {
    let Some(process) = selected.and_then(|pid| snapshot.processes.iter().find(|process| process.pid == pid)) else {
        return ActionState::NoSelection;
    };
    if may_signal(snapshot.uid, process.uid) { ActionState::Allowed } else { ActionState::NeedsRoot }
}

pub fn percent_text(value: Option<f32>) -> String {
    match value.filter(|value| value.is_finite() && *value >= 0.0) {
        None => UNKNOWN.to_string(),
        Some(value) if value < FINE_PERCENT_BELOW => format!("{value:.1}%"),
        Some(value) => format!("{value:.0}%"),
    }
}

pub fn uptime_text(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / DAY, seconds % DAY / HOUR, seconds % HOUR / MINUTE);
    let (days, hours, minutes) = (days.to_string(), hours.to_string(), minutes.to_string());
    if days != "0" {
        i18n::text_with("gui.health.uptime_days", &[("days", &days), ("hours", &hours)])
    } else if hours != "0" {
        i18n::text_with("gui.health.uptime_hours", &[("hours", &hours), ("minutes", &minutes)])
    } else {
        i18n::text_with("gui.health.uptime_minutes", &[("minutes", &minutes)])
    }
}

pub fn fraction(used: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (used as f64 / total as f64).clamp(0.0, 1.0) as f32 }
}

pub fn memory_used(memory: &Memory) -> u64 {
    memory.total.saturating_sub(memory.available)
}

pub fn swap_used(memory: &Memory) -> u64 {
    memory.swap_total.saturating_sub(memory.swap_free)
}

#[cfg(test)]
pub(crate) mod tests;

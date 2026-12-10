use std::collections::{BTreeMap, BTreeSet};

use super::{
    MAX_UNITS,
    init::InitSystem,
    unit::{ActiveState, BootState, Unit, UnitName},
};
use crate::parse::sections;

const LINE_LIMIT: usize = 512;
const DEFAULT_RUNLEVEL: &str = "default";

fn text(line: &[u8]) -> String {
    sections::text(line, LINE_LIMIT).unwrap_or_default()
}

fn openrc_state(line: &str) -> Option<(&str, ActiveState, &'static str)> {
    let (name, rest) = line.trim().split_once('[')?;
    let state = match rest.trim_end_matches(']').split_whitespace().next()? {
        "started" => (ActiveState::Active, "running"),
        "starting" => (ActiveState::Activating, "starting"),
        "stopping" => (ActiveState::Deactivating, "stopping"),
        "stopped" => (ActiveState::Inactive, "dead"),
        "inactive" => (ActiveState::Inactive, "inactive"),
        "crashed" => (ActiveState::Failed, "crashed"),
        _ => (ActiveState::Other, "unknown"),
    };
    Some((name.trim(), state.0, state.1))
}

fn runit_state(line: &str) -> Option<(&str, ActiveState, &'static str)> {
    let (name, status) = line.split_once('|')?;
    let state = match status.split(':').next().unwrap_or_default() {
        "run" => (ActiveState::Active, "running"),
        "finish" => (ActiveState::Deactivating, "stopping"),
        "down" | "" => (ActiveState::Inactive, "dead"),
        _ => (ActiveState::Other, "unknown"),
    };
    Some((name, state.0, state.1))
}

fn sysv_state(line: &str) -> Option<(&str, ActiveState, &'static str)> {
    let (mark, name) = line.trim().strip_prefix('[')?.split_once(']')?;
    let state = match mark.trim() {
        "+" => (ActiveState::Active, "running"),
        "-" => (ActiveState::Inactive, "dead"),
        _ => (ActiveState::Other, "unknown"),
    };
    Some((name.trim(), state.0, state.1))
}

fn procd_state(line: &str) -> Option<(&str, ActiveState, &'static str)> {
    let mut fields = line.splitn(3, '|');
    let name = fields.next()?;
    let state = match fields.nth(1)? {
        "running" => (ActiveState::Active, "running"),
        "active with no instances" => (ActiveState::Active, "exited"),
        "inactive" => (ActiveState::Inactive, "dead"),
        _ => (ActiveState::Other, "unknown"),
    };
    Some((name, state.0, state.1))
}

fn openrc_boot(lines: &[&[u8]]) -> BTreeMap<String, BootState> {
    lines
        .iter()
        .filter_map(|line| {
            let line = text(line);
            let (name, levels) = line.split_once('|')?;
            let default = levels.split_whitespace().any(|level| level == DEFAULT_RUNLEVEL);
            let boot = if default { BootState::Enabled } else { BootState::Static };
            (!levels.trim().is_empty()).then(|| (name.trim().to_string(), boot))
        })
        .collect()
}

fn enabled_names(lines: &[&[u8]]) -> BTreeSet<String> {
    lines.iter().map(|line| text(line).trim().to_string()).collect()
}

pub(super) fn units(init: InitSystem, listed: &[&[u8]], files: &[&[u8]]) -> Vec<Unit> {
    let levels = openrc_boot(files);
    let enabled = enabled_names(files);
    let mut seen = BTreeSet::new();
    listed
        .iter()
        .filter_map(|line| {
            let line = text(line);
            let (name, active, sub) = match init {
                InitSystem::OpenRc => openrc_state(&line)?,
                InitSystem::Runit => runit_state(&line)?,
                InitSystem::SysV => sysv_state(&line)?,
                InitSystem::Procd => procd_state(&line)?,
                InitSystem::Systemd => return None,
            };
            UnitName::for_init(init, name)?;
            let on = |yes: bool| if yes { BootState::Enabled } else { BootState::Disabled };
            let boot = match init {
                InitSystem::OpenRc => levels.get(name).copied().unwrap_or(BootState::Disabled),
                InitSystem::Procd => on(line.split('|').nth(1) == Some("0")),
                _ => on(enabled.contains(name)),
            };
            Some(Unit {
                name: name.to_string(),
                description: String::new(),
                load: "loaded".to_string(),
                active,
                sub: sub.to_string(),
                boot: Some(boot),
            })
        })
        .filter(|unit| seen.insert(unit.name.clone()))
        .take(MAX_UNITS)
        .collect()
}

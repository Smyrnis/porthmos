use std::collections::HashMap;
use std::time::Duration;

use porthmos_core::i18n::label as tr;
use porthmos_core::size_text;
use porthmos_core::{TunnelInfo, TunnelKey, TunnelKind, TunnelSpec, TunnelStats, TunnelStatus};

#[derive(Debug, Default)]
pub struct TunnelsState {
    pub rows: Vec<TunnelInfo>,
    pub jumps: HashMap<String, Vec<String>>,
    rates: HashMap<TunnelKey, (u64, u64)>,
}

impl TunnelsState {
    pub fn apply_list(&mut self, rows: Vec<TunnelInfo>) {
        self.rows = rows;
        let rows = &self.rows;
        self.rates.retain(|key, _| rows.iter().any(|row| row.spec.key() == *key));
    }

    pub fn apply_status(&mut self, key: &TunnelKey, status: TunnelStatus) {
        let Some(row) = self.rows.iter_mut().find(|row| row.spec.key() == *key) else {
            return;
        };
        if !matches!(status, TunnelStatus::Running { .. }) {
            self.rates.remove(key);
        }
        row.status = status;
    }

    pub fn apply_stats(&mut self, batch: &[(TunnelKey, TunnelStats)], elapsed: Duration) {
        for (key, stats) in batch {
            let Some(row) = self.rows.iter_mut().find(|row| row.spec.key() == *key) else {
                continue;
            };
            let up = per_second(row.stats.bytes_up, stats.bytes_up, elapsed);
            let down = per_second(row.stats.bytes_down, stats.bytes_down, elapsed);
            self.rates.insert(key.clone(), (up, down));
            row.stats = *stats;
        }
    }

    pub fn rate(&self, key: &TunnelKey) -> (u64, u64) {
        self.rates.get(key).copied().unwrap_or_default()
    }

    pub fn running_count(&self) -> usize {
        self.rows.iter().filter(|row| matches!(row.status, TunnelStatus::Running { .. })).count()
    }

    pub fn tab_label(&self) -> String {
        match self.running_count() {
            0 => tr("Tunnels"),
            count => format!("{} · {count}", tr("Tunnels")),
        }
    }
}

fn per_second(before: u64, after: u64, elapsed: Duration) -> u64 {
    let milliseconds = elapsed.as_millis();
    if milliseconds == 0 {
        return 0;
    }
    (u128::from(after.saturating_sub(before)) * 1000 / milliseconds).try_into().unwrap_or(u64::MAX)
}

pub fn row_path_text(info: &TunnelInfo) -> String {
    match (&info.spec.kind, &info.status) {
        (TunnelKind::Remote { listen, target }, TunnelStatus::Running { local }) if listen.port == 0 => {
            remote_path_text(&local.to_string(), target)
        }
        _ => path_text(&info.spec),
    }
}

fn remote_path_text(listen: &str, target: &porthmos_core::Endpoint) -> String {
    porthmos_core::i18n::text_with("gui.tunnels.remote_path", &[("listen", listen), ("target", &target.to_string())])
}

pub fn path_text(spec: &TunnelSpec) -> String {
    match &spec.kind {
        TunnelKind::Local { listen, target } => format!("{listen} → {target}"),
        TunnelKind::Dynamic { listen } => format!("{listen} (SOCKS)"),
        TunnelKind::Remote { listen, target } => remote_path_text(&listen.to_string(), target),
    }
}

pub fn via_text(connection: &str, hops: &[String]) -> String {
    if hops.is_empty() {
        return porthmos_core::i18n::text_with("gui.tunnels.via", &[("connection", connection)]);
    }
    let jump = hops.join(" → ");
    porthmos_core::i18n::text_with("gui.tunnels.via_jump", &[("jump", &jump), ("connection", connection)])
}

pub fn rate_text(bytes_per_second: u64) -> String {
    format!("{}/s", size_text(bytes_per_second))
}

pub fn total_text(bytes: u64) -> String {
    size_text(bytes)
}

#[cfg(test)]
mod tests;

//! The tunnels feature, engine half: saved port forwards, their lifecycle and the messages the desktop half uses.
//!
//! Plug it into the engine with `CoreBuilder::feature(Box::new(TunnelsFeature::load(&paths)?.0))`. The desktop half
//! lives in `porthmos-gui`; only the shell that registers the feature names this crate.

pub mod config;
mod message;
mod run;
#[cfg(test)]
mod testing;

use porthmos_kernel::{FeatureId, Forward, Summary};
pub use porthmos_tunnel::{
    Endpoint, Kind as TunnelKind, Listen, SpecError, StatsSnapshot as TunnelStats, TunnelKey, TunnelSpec,
};

pub use config::{Tunnels, TunnelsError, spec_error_text};
pub use message::{TunnelCommand, TunnelEvent, TunnelInfo, TunnelStatus};
pub use run::TunnelsFeature;

pub const ID: FeatureId = FeatureId("tunnels");

/// What the rest of the shell may know about the tunnels: how many run, which a disconnect would stop and which
/// local ports lead to a remote port. `rows` is the full list the feature published.
pub fn summarize(rows: &[TunnelInfo]) -> Summary {
    let mut summary = Summary { total: rows.len(), ..Summary::default() };
    for row in rows {
        match &row.status {
            TunnelStatus::Running { .. } => summary.active += 1,
            TunnelStatus::Starting => {}
            _ => continue,
        }
        *summary.active_on.entry(row.spec.connection.clone()).or_default() += 1;
        if let (TunnelStatus::Running { .. }, TunnelKind::Local { listen, target }) = (&row.status, &row.spec.kind)
            && matches!(target.host.as_str(), "127.0.0.1" | "localhost" | "::1")
        {
            summary.forwards.push(Forward {
                connection: row.spec.connection.clone(),
                remote_port: target.port,
                local_port: listen.port,
            });
        }
    }
    summary
}

#[cfg(test)]
mod tests;

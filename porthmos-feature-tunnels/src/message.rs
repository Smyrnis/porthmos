//! What the engine half and the desktop half of the tunnels feature say to each other.

use std::net::SocketAddr;

use porthmos_core::Message;
use porthmos_kernel::SessionId;
use porthmos_tunnel::{RunningTunnel, StartError, StatsSnapshot, TunnelKey, TunnelSpec};

#[derive(Debug, Clone, PartialEq)]
pub enum TunnelStatus {
    Stopped,
    Offline,
    Starting,
    Running { local: SocketAddr },
    Failed(Message),
    Lost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TunnelInfo {
    pub spec: TunnelSpec,
    pub status: TunnelStatus,
    pub stats: StatsSnapshot,
}

/// What the desktop asks the engine half of the feature to do; also its own task results.
pub enum TunnelCommand {
    Save {
        original: Option<TunnelKey>,
        spec: Box<TunnelSpec>,
    },
    Delete {
        key: TunnelKey,
    },
    Start {
        key: TunnelKey,
    },
    Stop {
        key: TunnelKey,
    },
    Restart {
        key: TunnelKey,
    },
    /// The start task finished (sent by the feature to itself).
    Started {
        key: TunnelKey,
        session: SessionId,
        start: u64,
        result: Result<RunningTunnel, StartError>,
    },
    /// The statistics timer fired (sent by the feature to itself).
    Tick,
}

/// What the engine half tells the desktop.
#[derive(Debug, Clone, PartialEq)]
pub enum TunnelEvent {
    List(Vec<TunnelInfo>),
    Status { key: TunnelKey, status: TunnelStatus },
    Stats(Vec<(TunnelKey, StatsSnapshot)>),
}

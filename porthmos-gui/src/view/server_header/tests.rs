use porthmos_core::{
    ActiveState, EnvironmentTier, HealthSnapshot, InitSystem, PortsSnapshot, ServicesSnapshot, Socket, SocketProtocol,
    SocketState,
};

use super::*;
use crate::services_view::tests::unit;

fn socket(local: &str) -> Socket {
    Socket {
        protocol: SocketProtocol::Tcp,
        local: local.to_string(),
        remote: String::new(),
        state: SocketState::Listen,
        owner: None,
    }
}

#[test]
fn the_chip_names_the_connection_and_its_tier() {
    assert_eq!(chip_text("dev-sftp", Some(EnvironmentTier::Dev)), "\u{25cf} dev-sftp \u{b7} Dev");
    assert_eq!(chip_text("dev-sftp", None), "\u{25cf} dev-sftp");
}

#[test]
fn the_overview_line_lists_what_the_host_reported() {
    let mut snapshot = HealthSnapshot {
        host: Default::default(),
        cpu: Default::default(),
        load: None,
        memory: None,
        disks: Vec::new(),
        interfaces: Vec::new(),
        processes: Vec::new(),
        uid: 0,
        problems: Vec::new(),
    };
    assert_eq!(overview_summary(&snapshot), None);
    snapshot.host.hostname = Some("web-01".into());
    snapshot.host.kernel = Some("6.1".into());
    snapshot.cpu.cores = Some(4);
    snapshot.host.uptime_seconds = Some(33 * 60);
    assert_eq!(overview_summary(&snapshot).as_deref(), Some("web-01 \u{b7} 6.1 \u{b7} 4 cores \u{b7} up 33m"));
}

#[test]
fn the_services_line_counts_running_and_failed() {
    let snapshot = ServicesSnapshot {
        units: vec![
            unit("a.service", ActiveState::Active, "running", None),
            unit("b.service", ActiveState::Failed, "failed", None),
            unit("c.service", ActiveState::Inactive, "dead", None),
        ],
        uid: 0,
        init: InitSystem::Systemd,
    };
    assert_eq!(
        services_summary(&snapshot).as_deref(),
        Some("systemd init \u{b7} 3 services \u{b7} 1 running \u{b7} 1 failed")
    );
}

#[test]
fn the_ports_line_splits_open_from_local() {
    let snapshot = PortsSnapshot {
        listening: vec![socket("0.0.0.0:22"), socket("[::]:80"), socket("127.0.0.1:6379"), socket("[::1]:5432")],
        connections: Vec::new(),
        interfaces: Vec::new(),
        uid: 0,
        problems: Vec::new(),
    };
    assert_eq!(
        ports_summary(&snapshot).as_deref(),
        Some("4 listening \u{b7} 2 open to the network \u{b7} 2 on this machine only")
    );
}

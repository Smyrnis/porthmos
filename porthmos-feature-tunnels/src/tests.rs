use std::net::SocketAddr;

use porthmos_tunnel::{Endpoint, Kind, Listen, StatsSnapshot, TunnelKey, TunnelSpec};

use super::*;

fn row(connection: &str, name: &str, kind: Kind, status: TunnelStatus) -> TunnelInfo {
    let spec = TunnelSpec {
        connection: connection.to_string(),
        name: name.to_string(),
        kind,
        allow_external: false,
        auto_start: false,
    };
    TunnelInfo { spec, status, stats: StatsSnapshot::default() }
}

fn forward(listen: u16, host: &str, target: u16) -> Kind {
    Kind::Local {
        listen: Listen { address: "127.0.0.1".parse().unwrap(), port: listen },
        target: Endpoint { host: host.to_string(), port: target },
    }
}

fn running() -> TunnelStatus {
    TunnelStatus::Running { local: SocketAddr::from(([127, 0, 0, 1], 1)) }
}

#[test]
fn the_summary_counts_what_runs_and_what_a_disconnect_would_stop() {
    let rows = vec![
        row("a", "one", forward(1, "db", 2), running()),
        row("a", "two", forward(3, "db", 4), TunnelStatus::Starting),
        row("a", "three", forward(5, "db", 6), TunnelStatus::Stopped),
        row("b", "four", forward(7, "db", 8), running()),
        row("b", "five", forward(9, "db", 10), TunnelStatus::Lost),
    ];

    let summary = summarize(&rows);

    assert_eq!((summary.active, summary.total), (2, 5));
    assert_eq!(summary.active_on.get("a"), Some(&2));
    assert_eq!(summary.active_on.get("b"), Some(&1));
}

#[test]
fn a_forward_lists_only_running_loopback_targets_with_their_ports() {
    let rows = vec![
        row("a", "web", forward(8080, "127.0.0.1", 80), running()),
        row("a", "alias", forward(8081, "localhost", 81), running()),
        row("a", "remote-host", forward(8082, "db.internal", 82), running()),
        row("a", "idle", forward(8083, "127.0.0.1", 83), TunnelStatus::Stopped),
    ];

    let forwards = summarize(&rows).forwards;

    assert_eq!(
        forwards,
        vec![
            Forward { connection: "a".to_string(), remote_port: 80, local_port: 8080 },
            Forward { connection: "a".to_string(), remote_port: 81, local_port: 8081 },
        ]
    );
    let _ = TunnelKey { connection: String::new(), name: String::new() };
}

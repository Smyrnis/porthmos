use porthmos_core::i18n;
use porthmos_core::{
    Check, CheckKind, CheckOutcome, NetInterface, PortsSnapshot, PortsState as PortsEvent, SessionId, Socket,
    SocketProtocol, SocketState,
};

pub fn reaches_network(local: &str) -> bool {
    let host = local.rsplit_once(':').map_or(local, |(host, _)| host).trim_matches(['[', ']']);
    !(host.starts_with("127.") || host == "::1" || host == "localhost")
}

const MISSING: &str = "\u{2014}";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PortsPane {
    #[default]
    Listening,
    Connections,
    Interfaces,
    Checks,
}

#[derive(Debug, Default)]
pub struct PortsState {
    pub session: Option<SessionId>,
    pub started: Option<SessionId>,
    pub state: Option<PortsEvent>,
    pub pane: PortsPane,
    pub filter: String,
    pub selected: Option<String>,
    pub checks: CheckForm,
    kept: Option<Box<PortsSnapshot>>,
}

impl PortsState {
    pub fn begin(&mut self, session: SessionId) {
        self.session = Some(session);
        self.state = None;
        self.kept = None;
        self.selected = None;
        self.checks.follow(session);
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.state = None;
        self.kept = None;
    }

    pub fn apply(&mut self, session: SessionId, state: PortsEvent) {
        if self.session != Some(session) {
            return;
        }
        if let Some(PortsEvent::Snapshot(snapshot)) = self.state.take() {
            self.kept = Some(snapshot);
        }
        if !matches!(state, PortsEvent::Failing(_)) {
            self.kept = None;
        }
        self.state = Some(state);
    }

    pub fn snapshot(&self) -> Option<&PortsSnapshot> {
        match &self.state {
            Some(PortsEvent::Snapshot(snapshot)) => Some(snapshot),
            Some(PortsEvent::Failing(_)) => self.kept.as_deref(),
            _ => None,
        }
    }

    pub fn failing(&self) -> bool {
        matches!(self.state, Some(PortsEvent::Failing(_)))
    }

    pub fn select(&mut self, key: String) {
        self.selected = if self.selected.as_ref() == Some(&key) { None } else { Some(key) };
    }

    pub fn selected_socket(&self) -> Option<&Socket> {
        let key = self.selected.as_deref()?;
        self.snapshot()?.listening.iter().find(|socket| socket_key(socket) == key)
    }
}

pub fn socket_key(socket: &Socket) -> String {
    format!("{}/{}", protocol_text(socket.protocol), socket.local)
}

pub fn port_of(local: &str) -> Option<u16> {
    local.rsplit_once(':')?.1.parse().ok()
}

pub fn host_of(local: &str) -> &str {
    local.rsplit_once(':').map_or(local, |(host, _)| host).trim_matches(['[', ']'])
}

pub fn listening_groups<'a>(sockets: Vec<&'a Socket>) -> (Vec<&'a Socket>, Vec<&'a Socket>) {
    let (mut open, mut local): (Vec<&Socket>, Vec<&Socket>) =
        sockets.into_iter().partition(|socket| reaches_network(&socket.local));
    for group in [&mut open, &mut local] {
        group.sort_by_key(|socket| (port_of(&socket.local).unwrap_or(u16::MAX), socket.local.clone()));
    }
    (open, local)
}

pub fn usually_text(socket: &Socket) -> String {
    port_of(&socket.local).and_then(porthmos_core::common_use).map_or_else(|| MISSING.to_string(), str::to_string)
}

pub fn tunnelled_to(rows: &[porthmos_core::TunnelInfo], connection: &str, port: u16) -> Option<u16> {
    use porthmos_core::{TunnelKind, TunnelStatus};
    rows.iter()
        .filter(|row| row.spec.connection == connection && matches!(row.status, TunnelStatus::Running { .. }))
        .find_map(|row| match &row.spec.kind {
            TunnelKind::Local { listen, target }
                if target.port == port && matches!(target.host.as_str(), "127.0.0.1" | "localhost" | "::1") =>
            {
                Some(listen.port)
            }
            _ => None,
        })
}

#[derive(Debug, Default)]
pub struct CheckForm {
    pub kind: CheckKind,
    pub host: String,
    pub port: String,
    pub running: bool,
    pub result: Option<(Check, CheckOutcome)>,
    session: Option<SessionId>,
}

impl CheckForm {
    fn follow(&mut self, session: SessionId) {
        if self.session != Some(session) {
            self.session = Some(session);
            self.running = false;
            self.result = None;
        }
    }

    pub fn ready(&self) -> Option<Check> {
        Check::new(self.kind, &self.host, &self.port).filter(|_| !self.running)
    }

    pub fn start(&mut self) -> Option<Check> {
        let check = self.ready()?;
        self.running = true;
        self.result = None;
        Some(check)
    }

    pub fn arrived(&mut self, session: SessionId, check: Check, outcome: CheckOutcome) {
        if self.session == Some(session) {
            self.running = false;
            self.result = Some((check, outcome));
        }
    }

    pub fn problem(&self) -> Option<String> {
        let host_bad = !self.host.trim().is_empty() && Check::new(CheckKind::Ping, &self.host, "").is_none();
        let port_bad = self.kind == CheckKind::Port
            && !self.port.trim().is_empty()
            && Check::new(CheckKind::Port, "host", &self.port).is_none();
        if host_bad {
            Some(i18n::text("gui.ports.check.bad_host"))
        } else {
            port_bad.then(|| i18n::text("gui.ports.check.bad_port"))
        }
    }
}

pub fn outcome_text(outcome: &CheckOutcome) -> String {
    let key = |name: &str| format!("gui.ports.check.{name}");
    match outcome {
        CheckOutcome::Open { millis: Some(millis) } => {
            i18n::text_with(&key("open_in"), &[("millis", &millis.to_string())])
        }
        CheckOutcome::Open { millis: None } => i18n::text(&key("open")),
        CheckOutcome::Refused => i18n::text(&key("refused")),
        CheckOutcome::TimedOut => i18n::text(&key("timed_out")),
        CheckOutcome::Unreachable => i18n::text(&key("unreachable")),
        CheckOutcome::NotResolved => i18n::text(&key("not_resolved")),
        CheckOutcome::Replies { sent, received, average } => {
            let (sent, received) = (sent.to_string(), received.to_string());
            let mut values = vec![("sent", sent.as_str()), ("received", received.as_str())];
            match average {
                Some(average) => {
                    values.push(("average", average));
                    i18n::text_with(&key("replies_in"), &values)
                }
                None => i18n::text_with(&key("replies"), &values),
            }
        }
        CheckOutcome::NoReply { sent } => i18n::text_with(&key("no_reply"), &[("sent", &sent.to_string())]),
        CheckOutcome::Addresses(found) => found.join(", "),
        CheckOutcome::NoTool => i18n::text(&key("no_tool")),
        CheckOutcome::Failed(reason) => i18n::text_with(&key("failed"), &[("reason", reason)]),
    }
}

pub fn succeeded(outcome: &CheckOutcome) -> bool {
    matches!(outcome, CheckOutcome::Open { .. } | CheckOutcome::Replies { .. } | CheckOutcome::Addresses(_))
}

pub fn protocol_text(protocol: SocketProtocol) -> &'static str {
    match protocol {
        SocketProtocol::Tcp => "TCP",
        SocketProtocol::Udp => "UDP",
    }
}

pub fn socket_state_text(state: SocketState) -> &'static str {
    match state {
        SocketState::Listen => "LISTEN",
        SocketState::Established => "ESTABLISHED",
        SocketState::SynSent => "SYN_SENT",
        SocketState::SynRecv => "SYN_RECV",
        SocketState::FinWait1 => "FIN_WAIT1",
        SocketState::FinWait2 => "FIN_WAIT2",
        SocketState::TimeWait => "TIME_WAIT",
        SocketState::Close => "CLOSE",
        SocketState::CloseWait => "CLOSE_WAIT",
        SocketState::LastAck => "LAST_ACK",
        SocketState::Closing => "CLOSING",
        SocketState::Other => MISSING,
    }
}

pub fn owner_text(socket: &Socket) -> String {
    match &socket.owner {
        Some((pid, name)) => format!("{name} ({pid})"),
        None => i18n::text("gui.ports.hidden"),
    }
}

pub fn owner_hint(uid: u32, socket: &Socket) -> Option<String> {
    (socket.owner.is_none() && uid != 0).then(|| i18n::text("gui.ports.run_as_root"))
}

pub fn interface_state_text(up: Option<bool>) -> String {
    match up {
        Some(true) => i18n::text("gui.ports.up"),
        Some(false) => i18n::text("gui.ports.down"),
        None => MISSING.to_string(),
    }
}

pub fn addresses_text(interface: &NetInterface) -> String {
    if interface.addresses.is_empty() { MISSING.to_string() } else { interface.addresses.join(", ") }
}

pub fn mac_text(interface: &NetInterface) -> String {
    interface.mac.clone().unwrap_or_else(|| MISSING.to_string())
}

pub fn mtu_text(interface: &NetInterface) -> String {
    interface.mtu.map_or_else(|| MISSING.to_string(), |mtu| mtu.to_string())
}

#[cfg(test)]
pub(crate) mod tests;

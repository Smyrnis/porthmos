use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use porthmos_broker::{Desk, DeskRequest, TunnelRequest, TunnelWay};
use porthmos_lfs::{from_os_path, to_os_path};
use porthmos_tunnel::{Endpoint, Kind, Listen, TunnelSpec};
use porthmos_vfs::{Entry, ErrorKind, FileKind, FileSystem, VfsPath, async_trait};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use super::super::super::{Engine, Internal, Location, SessionId, TunnelStatus};
use crate::config::tunnels::TunnelsError;

const DOWNLOADS: &str = "Downloads";
const USER_DIRS: &str = ".config/user-dirs.dirs";
const NOT_ANSWERING: &str = "the app did not answer";

pub(crate) enum DeskAction {
    Copy { session: SessionId, upload: bool, entry: Box<Entry>, folder: VfsPath },
    Tunnels { connection: String, reply: oneshot::Sender<Result<String, String>> },
    OpenTunnel { connection: String, request: TunnelRequest, reply: oneshot::Sender<Result<String, String>> },
}

pub(crate) struct CoreDesk {
    pub(crate) internal: UnboundedSender<Internal>,
    pub(crate) connection: String,
    pub(crate) session: SessionId,
    pub(crate) local: Arc<dyn FileSystem>,
    pub(crate) remote: Arc<dyn FileSystem>,
}

impl CoreDesk {
    async fn queue(&self, upload: bool, source: VfsPath, folder: VfsPath) -> Result<String, String> {
        let (from, to) = if upload { (&self.local, &self.remote) } else { (&self.remote, &self.local) };
        let found = from.stat(&source).await.map_err(|_| "the file could not be found")?;
        if found.kind != FileKind::File {
            return Err("only a single ordinary file can be transferred".to_string());
        }
        if !to.stat(&folder).await.is_ok_and(|folder| folder.is_dir()) {
            return Err(format!("there is no folder {}", folder.to_string_lossy()));
        }
        let name = source.file_name().and_then(|name| name.to_str()).ok_or("the file name cannot be used")?;
        let target = folder.join(name);
        match to.stat(&target).await {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Ok(_) => return Err(format!("{} already exists", target.to_string_lossy())),
            Err(_) => return Err("the destination could not be checked".to_string()),
        }
        let entry = Box::new(Entry {
            name: name.to_string(),
            path: source.clone(),
            is_dir: false,
            size: found.size,
            permissions: found.permissions,
            modified: found.modified,
            owner: None,
            group: None,
            link_target: None,
            hidden: false,
        });
        let action = DeskAction::Copy { session: self.session, upload, entry, folder };
        self.internal.send(Internal::Desk(action)).map_err(|_| NOT_ANSWERING)?;
        Ok(format!("added to the transfer queue, to be written as {}", target.to_string_lossy()))
    }

    async fn ask(
        &self, action: impl FnOnce(oneshot::Sender<Result<String, String>>) -> DeskAction,
    ) -> Result<String, String> {
        let (reply, answer) = oneshot::channel();
        self.internal.send(Internal::Desk(action(reply))).map_err(|_| NOT_ANSWERING)?;
        answer.await.map_err(|_| NOT_ANSWERING)?
    }
}

#[async_trait]
impl Desk for CoreDesk {
    async fn perform(&self, request: DeskRequest) -> Result<String, String> {
        let connection = self.connection.clone();
        match request {
            DeskRequest::Upload { file, folder } => {
                self.queue(true, from_os_path(Path::new(&file)), VfsPath::new(&folder)).await
            }
            DeskRequest::Download { file } => {
                let home = self.local.home().await.map_err(|_| "this computer has no home folder")?;
                let folder = to_os_path(&home);
                self.queue(false, VfsPath::new(&file), from_os_path(&downloads(&folder))).await
            }
            DeskRequest::Tunnels => self.ask(|reply| DeskAction::Tunnels { connection, reply }).await,
            DeskRequest::OpenTunnel(request) => {
                self.ask(|reply| DeskAction::OpenTunnel { connection, request, reply }).await
            }
        }
    }
}

fn downloads(home: &Path) -> PathBuf {
    let named = std::fs::read_to_string(home.join(USER_DIRS)).ok().and_then(|text| {
        let value = text.lines().find_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim_matches('"');
        match value.strip_prefix("$HOME/") {
            Some(inside) => Some(home.join(inside)),
            None => Some(PathBuf::from(value)).filter(|path| path.is_absolute()),
        }
    });
    named.unwrap_or_else(|| home.join(DOWNLOADS))
}

fn tunnel_spec(connection: String, request: TunnelRequest) -> Option<TunnelSpec> {
    let listen = Listen { address: std::net::Ipv4Addr::LOCALHOST.into(), port: request.listen_port };
    let target = request.target.map(|(host, port)| Endpoint { host, port });
    let kind = match request.way {
        TunnelWay::Local => Kind::Local { listen, target: target? },
        TunnelWay::Socks => Kind::Dynamic { listen },
        TunnelWay::Remote => Kind::Remote { listen, target: target? },
    };
    Some(TunnelSpec { connection, name: request.name, kind, allow_external: false, auto_start: false })
}

fn tunnel_line(spec: &TunnelSpec, status: &TunnelStatus) -> String {
    let way = |listen: &Listen| format!("{}:{}", listen.address, listen.port);
    let path = match &spec.kind {
        Kind::Local { listen, target } => {
            format!("kind=local listen={} target={}:{}", way(listen), target.host, target.port)
        }
        Kind::Dynamic { listen } => format!("kind=socks listen={}", way(listen)),
        Kind::Remote { listen, target } => {
            format!("kind=remote listen={} target={}:{}", way(listen), target.host, target.port)
        }
    };
    let state = match status {
        TunnelStatus::Starting => "starting".to_string(),
        TunnelStatus::Running { .. } => "running".to_string(),
        TunnelStatus::Stopped => "stopped".to_string(),
        TunnelStatus::Offline => "offline".to_string(),
        TunnelStatus::Failed(message) => format!("failed: {message}"),
        TunnelStatus::Lost => "lost".to_string(),
    };
    format!("name={} {path} state={state}\n", spec.name)
}

impl Engine {
    pub(crate) fn desk_action(&mut self, action: DeskAction) {
        match action {
            DeskAction::Copy { session, upload, entry, folder } => {
                let (from, to) = (Location::Local, Location::Session(session));
                let (from, to) = if upload { (from, to) } else { (to, from) };
                self.copy(from, vec![*entry], to, folder);
            }
            DeskAction::Tunnels { connection, reply } => {
                let listed: String = self
                    .tunnels
                    .iter()
                    .filter(|spec| spec.connection == connection)
                    .map(|spec| tunnel_line(spec, &self.tunnel_status(spec)))
                    .collect();
                let listed = if listed.is_empty() { "no saved tunnels\n".to_string() } else { listed };
                let _ = reply.send(Ok(listed));
            }
            DeskAction::OpenTunnel { connection, request, reply } => {
                let _ = reply.send(self.open_tunnel(connection, request));
            }
        }
    }

    fn open_tunnel(&mut self, connection: String, request: TunnelRequest) -> Result<String, String> {
        let spec = tunnel_spec(connection, request).ok_or("the tunnel needs a host and port")?;
        let key = spec.key();
        self.tunnels.upsert(None, spec).map_err(|error| match error {
            TunnelsError::Protected => "the tunnels file cannot be changed".to_string(),
            TunnelsError::Duplicate => "a tunnel with that name already exists".to_string(),
            TunnelsError::Invalid(error) => error.to_string(),
        })?;
        self.save_tunnels();
        self.publish_tunnels();
        self.start_tunnel(&key);
        Ok("the tunnel was saved and is starting; inspect_tunnel shows whether it runs".to_string())
    }
}

#[cfg(test)]
mod tests;

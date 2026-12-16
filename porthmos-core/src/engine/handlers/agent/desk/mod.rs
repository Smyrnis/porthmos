use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use porthmos_broker::{Desk, DeskRequest, TunnelDesk, TunnelDeskAction};
use porthmos_kernel::{Envelope, FeatureId};
use porthmos_lfs::{from_os_path, to_os_path};
use porthmos_vfs::{Entry, ErrorKind, FileKind, FileSystem, VfsPath, async_trait};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

use super::super::super::{Engine, Internal, Location, SessionId};

const DOWNLOADS: &str = "Downloads";
const USER_DIRS: &str = ".config/user-dirs.dirs";
/// The id of the tunnels feature; the agent's desk reaches it by message.
const TUNNELS_FEATURE: &str = "tunnels";
const NOT_ANSWERING: &str = "the app did not answer";

pub(crate) enum DeskAction {
    Copy { session: SessionId, upload: bool, entry: Box<Entry>, folder: VfsPath },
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

    /// Asks the tunnels feature, which is addressed by its id so this crate does not name it.
    async fn ask_tunnels(&self, connection: String, action: TunnelDeskAction) -> Result<String, String> {
        let (reply, answer) = oneshot::channel();
        let ask = TunnelDesk::new(connection, action, reply);
        let envelope = Envelope::new(FeatureId(TUNNELS_FEATURE), ask);
        self.internal.send(Internal::Feature(envelope)).map_err(|_| NOT_ANSWERING)?;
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
            DeskRequest::Tunnels => self.ask_tunnels(connection, TunnelDeskAction::List).await,
            DeskRequest::OpenTunnel(request) => self.ask_tunnels(connection, TunnelDeskAction::Open(request)).await,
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

impl Engine {
    pub(crate) fn desk_action(&mut self, action: DeskAction) {
        match action {
            DeskAction::Copy { session, upload, entry, folder } => {
                let (from, to) = (Location::Local, Location::Session(session));
                let (from, to) = if upload { (from, to) } else { (to, from) };
                self.copy(from, vec![*entry], to, folder);
            }
        }
    }
}

#[cfg(test)]
mod tests;

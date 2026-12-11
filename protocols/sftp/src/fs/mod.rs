use std::{
    io::SeekFrom,
    sync::{Arc, atomic::AtomicBool},
};

use futures_util::future::BoxFuture;
use porthmos_ssh::Session;
use porthmos_vfs::{
    DirItem, Entry, ErrorKind, FileKind, FileSystem, Metadata, ProtocolError, Reader, SearchQuery, SearchSender,
    VfsPath, Writer, async_trait, join_remote,
};
use russh_sftp::{
    client::{SftpSession, error::Error as SftpError, fs::Metadata as SftpMetadata},
    extensions::Statvfs,
    protocol::{FileAttributes, OpenFlags, Status, StatusCode},
};
use tokio::{io::AsyncSeekExt, sync::OnceCell};

use crate::{
    identities::Identities,
    subsystem::{SFTP_MAX_CONCURRENT_WRITES, SFTP_MAX_WRITE_PACKET_LEN},
};

pub const SFTP_RESUME_BACKOFF_BYTES: u64 = SFTP_MAX_CONCURRENT_WRITES as u64 * SFTP_MAX_WRITE_PACKET_LEN as u64;

pub struct SftpFs {
    session: Arc<Session>,
    sftp: Arc<SftpSession>,
    identities: OnceCell<Arc<Identities>>,
}

impl SftpFs {
    pub fn new(session: Arc<Session>, sftp: Arc<SftpSession>) -> Self {
        Self { session, sftp, identities: OnceCell::new() }
    }

    async fn identities(&self) -> Arc<Identities> {
        self.identities.get_or_init(|| async { Arc::new(Identities::load(&self.sftp).await) }).await.clone()
    }
}

pub fn sftp_error(error: SftpError) -> ProtocolError {
    let kind = match &error {
        SftpError::Status(status) if status.status_code == StatusCode::NoSuchFile => ErrorKind::NotFound,
        SftpError::Status(status) if status.status_code == StatusCode::PermissionDenied => ErrorKind::PermissionDenied,
        _ => ErrorKind::Other,
    };
    match &error {
        SftpError::Status(status) => ProtocolError::new(kind, anyhow::anyhow!(status_text(status))),
        _ => ProtocolError::new(kind, error),
    }
}

fn status_text(status: &Status) -> String {
    let code = status.status_code.to_string();
    let message = status.error_message.trim();
    if message.is_empty() || message.eq_ignore_ascii_case(&code) { code } else { format!("{code}: {message}") }
}

pub fn metadata_from_sftp(metadata: &SftpMetadata) -> Metadata {
    let kind = if metadata.is_symlink() {
        FileKind::Symlink
    } else if metadata.is_dir() {
        FileKind::Dir
    } else {
        FileKind::File
    };
    Metadata { size: metadata.len(), modified: metadata.mtime.map(u64::from), kind, permissions: metadata.permissions }
}

pub(crate) fn sftp_time(seconds: u64) -> u32 {
    u32::try_from(seconds).unwrap_or(u32::MAX)
}

fn available_bytes(stats: &Statvfs) -> u64 {
    stats.blocks_avail.saturating_mul(stats.fragment_size)
}

fn remote(path: &VfsPath) -> String {
    path.to_string_lossy().into_owned()
}

async fn rename_overwriting(sftp: &SftpSession, from: &str, to: &str) -> Result<(), SftpError> {
    if sftp.rename(from, to).await.is_ok() {
        return Ok(());
    }

    let backup = format!("{to}.bak");
    sftp.rename(to, &backup).await?;

    match sftp.rename(from, to).await {
        Ok(()) => {
            let _ = sftp.remove_file(&backup).await;
            Ok(())
        }
        Err(err) => {
            let _ = sftp.rename(&backup, to).await;
            Err(err)
        }
    }
}

fn remove_dir_recursive<'a>(sftp: &'a SftpSession, path: &'a str) -> BoxFuture<'a, Result<(), SftpError>> {
    Box::pin(async move {
        let children: Vec<_> = sftp.read_dir(path).await?.collect();

        for child in children {
            let child_path = join_remote(path, &child.file_name());
            if child.metadata().is_dir() {
                remove_dir_recursive(sftp, &child_path).await?;
            } else {
                sftp.remove_file(&child_path).await?;
            }
        }

        sftp.remove_dir(path).await
    })
}

#[async_trait]
impl FileSystem for SftpFs {
    fn server_info(&self) -> Option<String> {
        self.session.server_version()
    }

    fn can_open_shell(&self) -> bool {
        true
    }

    fn can_forward(&self) -> bool {
        true
    }

    fn forwarder(&self) -> Option<Arc<dyn porthmos_vfs::PortForwarder>> {
        Some(Arc::new(porthmos_ssh::SshForwarder::new(self.session.clone())))
    }

    fn runner(&self) -> Option<Arc<dyn porthmos_vfs::CommandRunner>> {
        Some(Arc::new(porthmos_ssh::SshRunner::new(self.session.clone())))
    }

    async fn open_shell(
        &self, term: &str, size: porthmos_vfs::ShellSize, env: &[(&str, &str)],
    ) -> Result<porthmos_vfs::ShellStream, ProtocolError> {
        porthmos_ssh::open_shell_stream(&self.session, term, size, env).await
    }

    async fn open_command(
        &self, command: &str, term: &str, size: porthmos_vfs::ShellSize,
    ) -> Result<porthmos_vfs::ShellStream, ProtocolError> {
        porthmos_ssh::open_command_stream(&self.session, command, term, size).await
    }

    async fn connection_alive(&self) -> Option<bool> {
        Some(!self.session.is_closed())
    }

    async fn free_space(&self, dir: &VfsPath) -> Result<Option<u64>, ProtocolError> {
        let stats = self.sftp.fs_info(remote(dir)).await.map_err(sftp_error)?;
        Ok(stats.as_ref().map(available_bytes))
    }

    async fn list(&self, dir: &VfsPath) -> Result<Vec<Entry>, ProtocolError> {
        let path = remote(dir);
        let mut entries = Vec::new();

        let listing = self.sftp.read_dir(&path).await.map_err(sftp_error)?;
        let identities = self.identities().await;

        for dir_entry in listing {
            let metadata = dir_entry.metadata();
            let name = dir_entry.file_name();
            let entry_path = join_remote(&path, &name);

            let is_dir = if metadata.is_symlink() {
                self.sftp.metadata(&entry_path).await.map(|resolved| resolved.is_dir()).unwrap_or(false)
            } else {
                metadata.is_dir()
            };

            let link_target = if metadata.is_symlink() {
                Some(self.sftp.read_link(&entry_path).await.unwrap_or_default())
            } else {
                None
            };
            let (owner, group) = identities.ownership(&metadata);

            entries.push(Entry {
                path: VfsPath::new(&entry_path),
                name,
                is_dir,
                size: metadata.len(),
                permissions: metadata.permissions,
                modified: metadata_from_sftp(&metadata).modified,
                owner,
                group,
                link_target,
                hidden: false,
            });
        }

        Ok(entries)
    }

    async fn read_dir(&self, dir: &VfsPath) -> Result<Vec<DirItem>, ProtocolError> {
        let path = remote(dir);
        Ok(self
            .sftp
            .read_dir(&path)
            .await
            .map_err(sftp_error)?
            .map(|dir_entry| {
                let name = dir_entry.file_name();
                DirItem {
                    path: VfsPath::new(&join_remote(&path, &name)),
                    metadata: metadata_from_sftp(&dir_entry.metadata()),
                    name,
                }
            })
            .collect())
    }

    async fn stat(&self, path: &VfsPath) -> Result<Metadata, ProtocolError> {
        Ok(metadata_from_sftp(&self.sftp.metadata(remote(path)).await.map_err(sftp_error)?))
    }

    async fn create_dir(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        self.sftp.create_dir(remote(path)).await.map_err(sftp_error)
    }

    async fn rename(&self, from: &VfsPath, to: &VfsPath) -> Result<(), ProtocolError> {
        rename_overwriting(&self.sftp, &remote(from), &remote(to)).await.map_err(sftp_error)
    }

    async fn remove_file(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        self.sftp.remove_file(remote(path)).await.map_err(sftp_error)
    }

    async fn delete(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        let path = remote(path);
        let metadata = self.sftp.symlink_metadata(&path).await.map_err(sftp_error)?;

        if metadata.is_dir() {
            remove_dir_recursive(&self.sftp, &path).await.map_err(sftp_error)
        } else {
            self.sftp.remove_file(&path).await.map_err(sftp_error)
        }
    }

    async fn remove_dir(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        self.sftp.remove_dir(remote(path)).await.map_err(sftp_error)
    }

    async fn set_modified(&self, path: &VfsPath, seconds: u64) -> Result<(), ProtocolError> {
        let stamp = sftp_time(seconds);
        let mut attributes = FileAttributes::empty();
        attributes.atime = Some(stamp);
        attributes.mtime = Some(stamp);
        self.sftp.set_metadata(remote(path), attributes).await.map_err(sftp_error)
    }

    fn can_set_modified(&self) -> bool {
        true
    }

    async fn set_permissions(&self, path: &VfsPath, mode: u32) -> Result<(), ProtocolError> {
        let mut attributes = FileAttributes::empty();
        attributes.permissions = Some(mode);
        self.sftp.set_metadata(remote(path), attributes).await.map_err(sftp_error)
    }

    fn can_set_permissions(&self) -> bool {
        true
    }

    async fn home(&self) -> Result<VfsPath, ProtocolError> {
        Ok(VfsPath::new(&self.sftp.canonicalize(".").await.map_err(sftp_error)?))
    }

    async fn open_read(&self, path: &VfsPath, offset: u64) -> Result<Reader, ProtocolError> {
        let mut file = self.sftp.open(remote(path)).await.map_err(sftp_error)?;
        file.seek(SeekFrom::Start(offset)).await?;
        Ok(Box::new(file))
    }

    async fn open_write(&self, path: &VfsPath, offset: u64) -> Result<Writer, ProtocolError> {
        let path = remote(path);
        if offset > 0
            && let Ok(mut file) = self.sftp.open_with_flags(&path, OpenFlags::WRITE | OpenFlags::CREATE).await
        {
            let mut size = FileAttributes::empty();
            size.size = Some(offset);
            let _ = file.set_metadata(size).await;
            file.seek(SeekFrom::Start(offset)).await?;
            return Ok(Writer { stream: Box::new(file), offset });
        }
        Ok(Writer { stream: Box::new(self.sftp.create(&path).await.map_err(sftp_error)?), offset: 0 })
    }

    fn resume_backoff(&self) -> u64 {
        SFTP_RESUME_BACKOFF_BYTES
    }

    async fn search(&self, query: SearchQuery, tx: SearchSender, cancel: Arc<AtomicBool>) {
        let identities = self.identities().await;
        crate::search::search_remote(&self.session, &self.sftp, &identities, query, tx, cancel).await;
    }
}

#[cfg(test)]
mod tests;

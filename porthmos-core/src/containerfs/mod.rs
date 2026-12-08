use std::{
    future::Future,
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::anyhow;
use porthmos_monitor::{ContainerRef, Privilege, in_container};
use porthmos_vfs::{
    CommandOutput, CommandRunner, DirItem, Entry, ErrorKind, FileSystem, Metadata, ProtocolError, Reader, StreamEnd,
    VfsPath, Writer, async_trait, posix,
};
use tokio::{
    io::{AsyncRead, ReadBuf},
    sync::oneshot,
};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(600);
const TRANSFERS: usize = 3;

pub(crate) struct ContainerFs {
    runner: Arc<dyn CommandRunner>,
    container: ContainerRef,
    privilege: Privilege,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or_default()
}

fn failure(stderr: &[u8], stdout: &[u8], status: Option<u32>, path: &VfsPath, name: &str) -> ProtocolError {
    let missing_shell = |bytes: &[u8]| {
        let text = String::from_utf8_lossy(bytes);
        text.contains("OCI runtime") || text.contains("executable file not found")
    };
    if matches!(status, Some(126 | 127)) && (missing_shell(stderr) || missing_shell(stdout)) {
        return ProtocolError::new(
            ErrorKind::Unsupported,
            anyhow!("this container has no shell, so its files can't be browsed"),
        );
    }
    posix::failure(stderr, status, path, name)
}

fn refuse_root(path: &VfsPath) -> Result<(), ProtocolError> {
    match path.parent() {
        Some(parent) if parent != *path => Ok(()),
        _ => Err(ProtocolError::new(ErrorKind::Other, anyhow!("the container's root folder can't be changed"))),
    }
}

struct CheckedReader {
    output: Box<dyn AsyncRead + Send + Unpin>,
    ended: Option<oneshot::Receiver<StreamEnd>>,
    path: VfsPath,
}

impl AsyncRead for CheckedReader {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let had_room = buf.remaining() > 0;
        ready!(Pin::new(&mut self.output).poll_read(cx, buf))?;
        if !had_room || buf.filled().len() != before {
            return Poll::Ready(Ok(()));
        }
        let Some(ended) = self.ended.as_mut() else {
            return Poll::Ready(Ok(()));
        };
        let end = ready!(Pin::new(ended).poll(cx)).unwrap_or_default();
        self.ended = None;
        Poll::Ready(match end.status {
            Some(0) => Ok(()),
            status => Err(io::Error::other(failure(&end.stderr, &[], status, &self.path, "cat"))),
        })
    }
}

impl ContainerFs {
    pub(crate) fn new(runner: Arc<dyn CommandRunner>, container: ContainerRef, privilege: Privilege) -> Self {
        Self { runner, container, privilege }
    }

    fn command(&self, input: bool, inner: &str) -> String {
        in_container(&self.container, self.privilege, input, inner)
    }

    async fn run(&self, inner: &str) -> Result<CommandOutput, ProtocolError> {
        let command = self.command(false, inner);
        tokio::time::timeout(COMMAND_TIMEOUT, self.runner.run(&command))
            .await
            .map_err(|_| ProtocolError::new(ErrorKind::Other, anyhow!("the container did not answer")))?
    }

    async fn run_ok(&self, inner: &str, path: &VfsPath) -> Result<(), ProtocolError> {
        let output = self.run(inner).await?;
        match output.status {
            Some(0) => Ok(()),
            status => {
                let name = inner.split(' ').next().unwrap_or_default();
                Err(failure(&output.stderr, &output.stdout, status, path, name))
            }
        }
    }

    async fn lines(&self, inner: &str, path: &VfsPath) -> Result<Vec<posix::Line>, ProtocolError> {
        let output = self.run(inner).await?;
        let listed = posix::parse(&String::from_utf8_lossy(&output.stdout), now());
        let partial = output.status == Some(1) && !output.stdout.is_empty();
        if output.status != Some(0) && !partial {
            return Err(failure(&output.stderr, &output.stdout, output.status, path, "ls"));
        }
        Ok(listed)
    }

    pub(crate) async fn probe(&self) -> Result<(), ProtocolError> {
        self.run_ok(":", &VfsPath::new("/")).await
    }
}

#[async_trait]
impl FileSystem for ContainerFs {
    async fn list(&self, dir: &VfsPath) -> Result<Vec<Entry>, ProtocolError> {
        let lines = self.lines(&posix::list(dir), dir).await?;
        Ok(lines
            .into_iter()
            .map(|line| Entry {
                is_dir: line.metadata.is_dir(),
                size: line.metadata.size,
                permissions: line.metadata.permissions,
                modified: line.metadata.modified,
                path: dir.join(&line.name),
                name: line.name,
                owner: Some(line.owner),
                group: Some(line.group),
                link_target: None,
                hidden: false,
            })
            .collect())
    }

    async fn read_dir(&self, dir: &VfsPath) -> Result<Vec<DirItem>, ProtocolError> {
        let lines = self.lines(&posix::list(dir), dir).await?;
        Ok(lines
            .into_iter()
            .map(|line| DirItem { path: dir.join(&line.name), name: line.name, metadata: line.metadata })
            .collect())
    }

    async fn stat(&self, path: &VfsPath) -> Result<Metadata, ProtocolError> {
        let lines = self.lines(&posix::stat(path), path).await?;
        lines
            .into_iter()
            .next()
            .map(|line| line.metadata)
            .ok_or_else(|| ProtocolError::new(ErrorKind::NotFound, anyhow!("{path} not found")))
    }

    async fn create_dir(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        self.run_ok(&posix::mkdir(path), path).await
    }

    async fn rename(&self, from: &VfsPath, to: &VfsPath) -> Result<(), ProtocolError> {
        refuse_root(from)?;
        match self.stat(to).await {
            Ok(metadata) if metadata.is_dir() => {
                return Err(ProtocolError::new(ErrorKind::Other, anyhow!("{to} already exists")));
            }
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        self.run_ok(&posix::rename(from, to), from).await
    }

    async fn remove_file(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        self.run_ok(&posix::remove(path), path).await
    }

    async fn remove_dir(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        refuse_root(path)?;
        self.run_ok(&posix::remove_dir(path), path).await
    }

    async fn delete(&self, path: &VfsPath) -> Result<(), ProtocolError> {
        refuse_root(path)?;
        self.stat(path).await?;
        self.run_ok(&posix::remove_tree(path), path).await
    }

    async fn home(&self) -> Result<VfsPath, ProtocolError> {
        Ok(VfsPath::new("/"))
    }

    async fn open_read(&self, path: &VfsPath, offset: u64) -> Result<Reader, ProtocolError> {
        let command = self.command(false, &posix::read_from(path, offset));
        let stream = self.runner.open_stream(&command, &[]).await?;
        Ok(Box::new(CheckedReader { output: stream.output, ended: Some(stream.ended), path: path.clone() }))
    }

    async fn open_write(&self, path: &VfsPath, offset: u64) -> Result<Writer, ProtocolError> {
        let inner = if offset > 0 { posix::append(path) } else { posix::create(path) };
        let stream = self.runner.open_sink(&self.command(true, &inner)).await?;
        Ok(Writer { stream, offset })
    }

    async fn set_modified(&self, path: &VfsPath, seconds: u64) -> Result<(), ProtocolError> {
        self.run_ok(&posix::touch(path, seconds), path).await
    }

    fn can_set_modified(&self) -> bool {
        true
    }

    async fn set_permissions(&self, path: &VfsPath, mode: u32) -> Result<(), ProtocolError> {
        self.run_ok(&posix::chmod(path, mode), path).await
    }

    fn can_set_permissions(&self) -> bool {
        true
    }

    async fn free_space(&self, dir: &VfsPath) -> Result<Option<u64>, ProtocolError> {
        let output = self.run(&posix::free_space(dir)).await?;
        Ok(posix::parse_free_space(&String::from_utf8_lossy(&output.stdout)))
    }

    fn time_resolution(&self) -> u64 {
        60
    }

    fn transfer_limit(&self) -> Option<usize> {
        Some(TRANSFERS)
    }
}

#[cfg(test)]
mod tests;

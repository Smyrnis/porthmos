//! Downloads a program that is not part of Porthmos, at a version and checksum fixed in the source.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

use crate::{
    fetch::{FetchError, Fetcher},
    unpack::extract_binary_named,
};

const PARTIAL: &str = ".partial";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(1800);
const MAX_MEMBER_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Pinned<'a> {
    pub version: &'a str,
    pub url: &'a str,
    pub sha256: &'a str,
    /// The exact size of the download.
    pub bytes: u64,
    /// Archive paths to keep; the first is the program to run.
    pub members: &'a [&'a str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedError {
    Cancelled,
    Failed(String),
}

impl fmt::Display for PinnedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("the download was cancelled"),
            Self::Failed(reason) => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for PinnedError {}

fn disk(error: io::Error) -> PinnedError {
    PinnedError::Failed(format!("couldn't write the download: {}", error.kind()))
}

fn file_name(member: &str) -> &str {
    member.rsplit('/').next().unwrap_or(member)
}

/// The program, when every member of this version is on disk.
pub fn installed(folder: &Path, pin: &Pinned<'_>) -> Option<PathBuf> {
    let version = folder.join(pin.version);
    let complete = pin.members.iter().all(|member| version.join(file_name(member)).is_file());
    complete.then(|| pin.members.first().map(|first| version.join(file_name(first))))?
}

pub fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub async fn install(
    folder: &Path, pin: &Pinned<'_>, https_only: bool, cancel: &AtomicBool, progress: &mut (dyn FnMut(u64, u64) + Send),
) -> Result<PathBuf, PinnedError> {
    let partial = folder.join(PARTIAL);
    remove(&partial).map_err(disk)?;
    let outcome = install_into(folder, &partial, pin, https_only, cancel, progress).await;
    let _ = remove(&partial);
    outcome
}

async fn install_into(
    folder: &Path, partial: &Path, pin: &Pinned<'_>, https_only: bool, cancel: &AtomicBool,
    progress: &mut (dyn FnMut(u64, u64) + Send),
) -> Result<PathBuf, PinnedError> {
    let files = partial.join("files");
    fs::create_dir_all(&files).map_err(disk)?;
    let archive = partial.join("archive");
    let fetcher = Fetcher::new("Porthmos", DOWNLOAD_TIMEOUT, https_only)
        .map_err(|error| PinnedError::Failed(error.to_string()))?;
    fetcher.get_to_file(pin.url, &archive, pin.bytes, pin.sha256, cancel, progress).await.map_err(
        |error| match error {
            FetchError::Cancelled => PinnedError::Cancelled,
            other => PinnedError::Failed(other.to_string()),
        },
    )?;
    let members: Vec<(String, PathBuf)> =
        pin.members.iter().map(|member| (member.to_string(), files.join(file_name(member)))).collect();
    tokio::task::spawn_blocking(move || {
        members
            .iter()
            .try_for_each(|(member, to)| extract_binary_named(&archive, to, MAX_MEMBER_BYTES, member))
            .map_err(|error| PinnedError::Failed(error.to_string()))
    })
    .await
    .map_err(|error| PinnedError::Failed(error.to_string()))??;
    let version = folder.join(pin.version);
    remove(&version).map_err(disk)?;
    fs::rename(&files, &version).map_err(disk)?;
    for entry in fs::read_dir(folder).map_err(disk)?.flatten() {
        if entry.file_name() != pin.version && entry.path() != partial {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    installed(folder, pin).ok_or_else(|| PinnedError::Failed("the download is incomplete".to_string()))
}

#[cfg(test)]
mod tests;

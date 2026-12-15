use std::sync::atomic::AtomicBool;

use super::*;
use crate::sha256_hex;
use crate::testing::{Route, TestServer, archive_with};

const MEMBERS: [&str; 2] = ["package/bin/runtime", "package/bin/lib.node"];

fn archive() -> Vec<u8> {
    archive_with(&[("package/bin/runtime", b"run"), ("package/bin/lib.node", b"lib"), ("package/extra", b"no")])
}

struct Case {
    server: TestServer,
    url: String,
    sha256: String,
    bytes: u64,
}

async fn case(served: Vec<u8>, pinned: &[u8]) -> Case {
    let server = TestServer::start(vec![("/a.tgz", Route::Body(served))]).await;
    let url = server.url("/a.tgz");
    Case { server, url, sha256: sha256_hex(pinned), bytes: pinned.len() as u64 }
}

impl Case {
    fn pin<'a>(&'a self, version: &'a str) -> Pinned<'a> {
        Pinned { version, url: &self.url, sha256: &self.sha256, bytes: self.bytes, members: &MEMBERS }
    }

    async fn install(&self, folder: &Path, version: &str) -> Result<PathBuf, PinnedError> {
        let _keep = &self.server;
        install(folder, &self.pin(version), false, &AtomicBool::new(false), &mut |_, _| {}).await
    }
}

fn entries(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|listed| listed.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

#[tokio::test]
async fn only_the_listed_members_are_installed() {
    let (folder, case) = (tempfile::tempdir().unwrap(), case(archive(), &archive()).await);
    assert_eq!(installed(folder.path(), &case.pin("1.0")), None);
    let program = case.install(folder.path(), "1.0").await.unwrap();
    assert_eq!(program, folder.path().join("1.0/runtime"));
    assert_eq!(installed(folder.path(), &case.pin("1.0")), Some(program));
    assert_eq!(entries(&folder.path().join("1.0")), ["lib.node", "runtime"]);
    assert_eq!(entries(folder.path()), ["1.0"]);
}

#[tokio::test]
async fn a_wrong_checksum_leaves_nothing() {
    let other =
        archive_with(&[("package/bin/runtime", b"bad"), ("package/bin/lib.node", b"lib"), ("package/extra", b"no")]);
    let folder = tempfile::tempdir().unwrap();
    let mut case = case(other.clone(), &archive()).await;
    case.bytes = other.len() as u64;
    assert!(case.install(folder.path(), "1.0").await.is_err());
    assert_eq!(entries(folder.path()), Vec::<String>::new());
}

#[tokio::test]
async fn a_cut_off_download_is_not_installed_and_a_retry_succeeds() {
    let folder = tempfile::tempdir().unwrap();
    let whole = archive();
    let short = case(whole[..whole.len() / 2].to_vec(), &whole).await;
    assert!(short.install(folder.path(), "1.0").await.is_err());
    assert_eq!(installed(folder.path(), &short.pin("1.0")), None);
    let again = case(whole.clone(), &whole).await;
    assert!(again.install(folder.path(), "1.0").await.is_ok());
}

#[tokio::test]
async fn a_left_over_partial_folder_is_cleared() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".partial/files")).unwrap();
    std::fs::write(folder.path().join(".partial/files/runtime"), b"half").unwrap();
    let case = case(archive(), &archive()).await;
    assert_eq!(installed(folder.path(), &case.pin("1.0")), None);
    case.install(folder.path(), "1.0").await.unwrap();
    assert_eq!(std::fs::read(folder.path().join("1.0/runtime")).unwrap(), b"run");
    assert_eq!(entries(folder.path()), ["1.0"]);
}

#[tokio::test]
async fn a_new_version_removes_the_old_one() {
    let folder = tempfile::tempdir().unwrap();
    let case = case(archive(), &archive()).await;
    case.install(folder.path(), "1.0").await.unwrap();
    case.install(folder.path(), "2.0").await.unwrap();
    assert_eq!(entries(folder.path()), ["2.0"]);
    remove(folder.path()).unwrap();
    remove(folder.path()).unwrap();
}

#[tokio::test]
async fn a_cancelled_download_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let case = case(archive(), &archive()).await;
    let outcome = install(folder.path(), &case.pin("1.0"), false, &AtomicBool::new(true), &mut |_, _| {}).await;
    assert_eq!(outcome, Err(PinnedError::Cancelled));
}

#[tokio::test]
async fn plain_http_is_refused_when_https_is_required() {
    let folder = tempfile::tempdir().unwrap();
    let case = case(archive(), &archive()).await;
    let outcome = install(folder.path(), &case.pin("1.0"), true, &AtomicBool::new(false), &mut |_, _| {}).await;
    assert!(matches!(outcome, Err(PinnedError::Failed(_))));
}

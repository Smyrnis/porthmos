use porthmos_vfs::testing::FakeRunner;

use super::*;

fn fs(runner: FakeRunner, privilege: Privilege) -> ContainerFs {
    ContainerFs::new(Arc::new(runner), ContainerRef::new("abc123").unwrap(), privilege)
}

#[tokio::test]
async fn the_root_folder_is_never_removed_or_renamed() {
    let fs = fs(FakeRunner::default(), Privilege::Direct);
    let root = VfsPath::new("/");

    assert!(fs.delete(&root).await.is_err());
    assert!(fs.remove_dir(&root).await.is_err());
    assert!(fs.rename(&root, &VfsPath::new("/other")).await.is_err());
}

#[test]
fn every_command_runs_inside_the_container_with_the_path_quoted() {
    let fs = fs(FakeRunner::default(), Privilege::Sudo);

    let command = fs.command(true, &posix::create(&VfsPath::new("/srv/it's $x")));

    assert!(command.starts_with("sudo -n docker exec -i abc123 sh -c '"), "{command}");
    assert!(!command.contains(" it's "), "{command}");
}

#[test]
fn a_container_without_a_shell_says_so() {
    let error = failure(b"", b"OCI runtime exec failed: exec: \"sh\"", Some(127), &VfsPath::new("/"), "ls");

    assert_eq!(error.kind(), ErrorKind::Unsupported);
}

#[cfg(target_os = "linux")]
mod on_this_machine {
    use porthmos_vfs::{CommandStream, StreamEnd};
    use tokio::{
        io::{AsyncReadExt, AsyncWrite, AsyncWriteExt},
        process::Command,
    };

    use super::*;

    struct LocalShell;

    fn local(command: &str) -> String {
        format!("docker() {{ while [ \"$1\" != abc123 ]; do shift; done; shift; \"$@\"; }}; {command}")
    }

    #[async_trait]
    impl CommandRunner for LocalShell {
        async fn run_with_input(&self, command: &str, _input: &[u8]) -> Result<CommandOutput, ProtocolError> {
            let output = Command::new("sh").arg("-c").arg(local(command)).output().await.unwrap();
            let status = output.status.code().map(|code| code as u32);
            Ok(CommandOutput { stdout: output.stdout, stderr: output.stderr, status })
        }

        async fn open_stream(&self, command: &str, input: &[u8]) -> Result<CommandStream, ProtocolError> {
            let output = self.run_with_input(command, input).await?;
            let (tx, ended) = oneshot::channel();
            let _ = tx.send(StreamEnd { status: output.status, stderr: output.stderr });
            Ok(CommandStream { output: Box::new(io::Cursor::new(output.stdout)), ended })
        }

        async fn open_sink(&self, command: &str) -> Result<Box<dyn AsyncWrite + Send + Unpin>, ProtocolError> {
            let mut child =
                Command::new("sh").arg("-c").arg(local(command)).stdin(std::process::Stdio::piped()).spawn().unwrap();
            let input = child.stdin.take().unwrap();
            tokio::spawn(async move { child.wait().await });
            Ok(Box::new(input))
        }
    }

    #[tokio::test]
    async fn files_can_be_made_listed_read_renamed_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let root = VfsPath::new(&dir.path().to_string_lossy());
        let fs = ContainerFs::new(Arc::new(LocalShell), ContainerRef::new("abc123").unwrap(), Privilege::Direct);
        let folder = root.join("a folder");
        fs.create_dir(&folder).await.unwrap();

        let file = folder.join("it's.txt");
        let mut writer = fs.open_write(&file, 0).await.unwrap();
        writer.stream.write_all(b"hello").await.unwrap();
        writer.stream.shutdown().await.unwrap();
        drop(writer);
        while fs.stat(&file).await.map(|metadata| metadata.size).unwrap_or(0) < 5 {
            tokio::task::yield_now().await;
        }

        let names: Vec<String> = fs.list(&folder).await.unwrap().into_iter().map(|entry| entry.name).collect();
        assert_eq!(names, ["it's.txt"]);
        let mut text = String::new();
        fs.open_read(&file, 1).await.unwrap().read_to_string(&mut text).await.unwrap();
        assert_eq!(text, "ello");
        fs.rename(&file, &folder.join("renamed")).await.unwrap();
        assert_eq!(fs.stat(&file).await.unwrap_err().kind(), ErrorKind::NotFound);
        fs.delete(&folder).await.unwrap();
        assert!(fs.list(&root).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn reading_a_missing_file_ends_in_an_error() {
        let fs = ContainerFs::new(Arc::new(LocalShell), ContainerRef::new("abc123").unwrap(), Privilege::Direct);

        let mut reader = fs.open_read(&VfsPath::new("/no/such/file"), 0).await.unwrap();

        assert!(reader.read_to_end(&mut Vec::new()).await.is_err());
    }
}

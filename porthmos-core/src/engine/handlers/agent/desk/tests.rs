use porthmos_lfs::LocalFs;

use super::*;

#[test]
fn an_agent_tunnel_listens_on_this_machine_only_and_does_not_start_by_itself() {
    for way in [TunnelWay::Local, TunnelWay::Socks, TunnelWay::Remote] {
        let target = (way != TunnelWay::Socks).then(|| ("db".to_string(), 5432));
        let request = TunnelRequest { name: "t".to_string(), way, listen_port: 9000, target };

        let spec = tunnel_spec("box".to_string(), request).unwrap();

        let (Kind::Local { listen, .. } | Kind::Dynamic { listen } | Kind::Remote { listen, .. }) = &spec.kind;
        assert!(listen.address.is_loopback());
        assert!(!spec.allow_external && !spec.auto_start);
    }
}

#[tokio::test]
async fn a_transfer_is_queued_only_when_nothing_would_be_replaced() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("to")).unwrap();
    std::fs::write(folder.path().join("a.txt"), b"a").unwrap();
    let local: Arc<dyn FileSystem> = Arc::new(LocalFs::new(folder.path().to_path_buf()));
    let (internal, mut sent) = tokio::sync::mpsc::unbounded_channel();
    let desk = CoreDesk { internal, connection: "box".into(), session: 1, local: local.clone(), remote: local };
    let source = from_os_path(&folder.path().join("a.txt"));
    let to = from_os_path(&folder.path().join("to"));

    desk.queue(true, source.clone(), to.clone()).await.unwrap();
    assert!(matches!(sent.try_recv(), Ok(Internal::Desk(DeskAction::Copy { upload: true, .. }))));

    std::fs::write(folder.path().join("to").join("a.txt"), b"kept").unwrap();
    assert!(desk.queue(true, source, to.clone()).await.is_err());
    assert!(desk.queue(true, to.clone(), to).await.is_err());
    assert!(sent.try_recv().is_err());
}

#[test]
fn downloads_follow_the_folder_the_desktop_names() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(downloads(home.path()), home.path().join("Downloads"));

    std::fs::create_dir(home.path().join(".config")).unwrap();
    std::fs::write(home.path().join(USER_DIRS), "# set by xdg\nXDG_DOWNLOAD_DIR=\"$HOME/Λήψεις\"\n").unwrap();
    assert_eq!(downloads(home.path()), home.path().join("Λήψεις"));
}

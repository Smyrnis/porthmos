#![cfg(unix)]

use std::time::Duration;

use crate::app::Message;
use crate::drawer::TerminalSource;
use crate::testing::Harness;

#[tokio::test]
async fn a_file_dropped_on_the_history_view_is_not_typed_into_the_hidden_shell() {
    let mut harness = Harness::new();
    let scratch = tempfile::tempdir().unwrap();
    let wanted = crate::drawer::Wanted {
        id: 1,
        source: TerminalSource::Local,
        directory: Some(porthmos_core::from_os_path(&scratch.path().canonicalize().unwrap())),
        placement: crate::drawer::Placement::NewTab,
    };
    harness.app.start_local_terminal(wanted);
    harness.press(Message::HistoryViewSelected);
    let frame = harness.app.frame();
    let top = crate::geometry::drawer_top(&frame, harness.app.drawer_px());
    let at = iced::Point::new(frame.workspace.x + frame.workspace.width / 2.0, top + 10.0);
    let dropped = scratch.path().join("zzz-dropped-marker");

    let swallowed = harness.app.drop_into_terminal(at, &[dropped]);

    assert!(swallowed);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let snapshot = harness.app.drawer().active_pane().unwrap().snapshot().unwrap();
    let screen: Vec<String> = (0..snapshot.size.rows).map(|row| snapshot.row_text(row)).collect();
    assert!(!screen.iter().any(|line| line.contains("zzz-dropped-marker")), "{screen:?}");
}

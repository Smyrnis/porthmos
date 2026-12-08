use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use porthmos_monitor::{ContainerRef, LogSource, Privilege, ResourceKind, ResourceRef, ResourceVerb};
use porthmos_vfs::{
    CommandOutput,
    testing::{FakeFs, FakeRunner},
};
use tokio::time::timeout;

use crate::{
    LogState, Severity,
    engine::{
        Command, Event, SessionId,
        testing::{TestEngine, test_engine},
    },
};

type Changes = Arc<Mutex<Vec<String>>>;

fn token_of(input: &str) -> String {
    let start = input.find("@@").expect("the script names its token") + 2;
    input[start..start + input[start..].find(':').unwrap()].to_string()
}

fn server(t: &mut TestEngine, rows: &'static str, used: &'static str, status: u32) -> (SessionId, Changes) {
    let changes: Changes = Arc::default();
    let seen = changes.clone();
    let runner = FakeRunner::new();
    runner.respond_with(move |input| {
        let (stdout, stderr, status) = if input.contains("m resources") {
            let t = token_of(input);
            let text =
                format!("@@{t}:os\nLinux\n@@{t}:access\ndirect\n@@{t}:resources\n{rows}@@{t}:used\n{used}@@{t}:end\n");
            (text, String::new(), 0)
        } else {
            seen.lock().unwrap().push(input.to_string());
            (String::new(), "Container x Stopping\nError response: nope\n".to_string(), status)
        };
        Ok(CommandOutput { stdout: stdout.into_bytes(), stderr: stderr.into_bytes(), status: Some(status) })
    });
    (t.add_session_with("prod", Arc::new(FakeFs::new().with_runner(runner))), changes)
}

async fn until(t: &mut TestEngine, mut done: impl FnMut(&Event) -> bool) {
    loop {
        if t.drain().iter().any(&mut done) {
            return;
        }
        let internal = timeout(Duration::from_secs(300), t.internal.recv()).await.expect("progress").unwrap();
        t.engine.handle_internal(internal);
    }
}

async fn list(t: &mut TestEngine, session: SessionId, kind: ResourceKind) {
    t.engine.handle_command(Command::ListDocker { session, kind });
    until(t, |event| matches!(event, Event::Docker { list: Ok(_), .. })).await;
}

fn act(t: &mut TestEngine, session: SessionId, kind: ResourceKind, name: &str, verb: ResourceVerb) {
    let reference = ResourceRef::new(name).unwrap();
    t.engine.handle_command(Command::DockerAction { session, kind, reference, verb });
}

#[tokio::test(start_paused = true)]
async fn only_a_listed_unused_volume_is_removed() {
    let mut t = test_engine();
    let (session, changes) = server(&mut t, "free\tlocal\nbusy\tlocal\n", "busy\t/db\n", 0);
    list(&mut t, session, ResourceKind::Volumes).await;

    act(&mut t, session, ResourceKind::Volumes, "busy", ResourceVerb::Remove);
    act(&mut t, session, ResourceKind::Volumes, "stranger", ResourceVerb::Remove);
    act(&mut t, session, ResourceKind::Images, "free", ResourceVerb::Remove);
    assert_eq!(t.notices().len(), 3);

    act(&mut t, session, ResourceKind::Volumes, "free", ResourceVerb::Remove);
    until(&mut t, |event| matches!(event, Event::Docker { .. })).await;

    let ran = changes.lock().unwrap().clone();
    assert_eq!(ran.len(), 1);
    assert!(ran[0].contains("docker volume rm free </dev/null"), "{}", ran[0]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_compose_action_reports_the_error_line() {
    let mut t = test_engine();
    let (session, _) = server(&mut t, "shop\tweb\trunning\tshop-web-1\n", "", 1);
    list(&mut t, session, ResourceKind::Projects).await;

    act(&mut t, session, ResourceKind::Projects, "shop", ResourceVerb::Stop);

    let mut shown = String::new();
    until(&mut t, |event| match event {
        Event::Notice { severity: Severity::Error, message } => {
            shown = message.to_string();
            true
        }
        _ => false,
    })
    .await;
    assert!(shown.contains("Error response: nope"), "{shown}");
}

#[tokio::test(start_paused = true)]
async fn project_logs_need_a_listed_project() {
    let mut t = test_engine();
    let (session, _) = server(&mut t, "shop\tweb\trunning\tshop-web-1\n", "", 0);
    list(&mut t, session, ResourceKind::Projects).await;
    let source =
        |name: &str| LogSource::Project { project: ContainerRef::new(name).unwrap(), privilege: Privilege::Direct };

    t.engine.handle_command(Command::StartLog { id: 1, session, source: source("other"), initial_lines: 10 });

    assert!(t.drain().iter().any(|e| matches!(e, Event::Log { state: LogState::Unavailable(_), .. })));
    assert!(t.engine.project_was_listed(session, &ContainerRef::new("shop").unwrap()));
}

#[tokio::test(start_paused = true)]
async fn prune_and_pull_need_that_list_on_screen_and_run_once() {
    let mut t = test_engine();
    let (session, changes) = server(&mut t, "free\tlocal\n", "", 0);
    let prune = porthmos_monitor::DockerTask::Prune(ResourceKind::Volumes);
    t.engine.handle_command(Command::DockerTask { session, task: prune.clone() });
    assert_eq!(t.notices().len(), 1);
    assert!(changes.lock().unwrap().is_empty());

    list(&mut t, session, ResourceKind::Volumes).await;
    let pull = porthmos_monitor::DockerTask::Pull(ResourceRef::new("nginx").unwrap());
    t.engine.handle_command(Command::DockerTask { session, task: pull });
    assert_eq!(t.notices().len(), 1);

    t.engine.handle_command(Command::DockerTask { session, task: prune });
    until(&mut t, |event| matches!(event, Event::Docker { .. })).await;

    let ran = changes.lock().unwrap().clone();
    assert_eq!(ran.len(), 1);
    assert!(ran[0].contains("docker volume prune -f </dev/null"), "{ran:?}");
}

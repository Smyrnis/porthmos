use std::sync::Arc;

use porthmos_monitor::ContainerRef;
use porthmos_vfs::{
    CommandOutput, ShellSize,
    testing::{FakeFs, FakeRunner},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::engine::{
    Command, Event,
    testing::{TestEngine, test_engine},
};

const SIZE: ShellSize = ShellSize { columns: 80, rows: 24 };

async fn next_terminal_event(t: &mut TestEngine) -> Event {
    loop {
        let event = t.next_event().await;
        if matches!(event, Event::TerminalOpened { .. } | Event::TerminalOpenFailed { .. }) {
            return event;
        }
    }
}

#[tokio::test]
async fn opening_a_terminal_answers_with_the_stream() {
    let mut t = test_engine();
    let session = t.add_session_with("srv", Arc::new(FakeFs::new().with_shell()));

    t.engine.handle_command(Command::OpenTerminal { id: 5, session, size: SIZE });

    let Event::TerminalOpened { id, session: opened, stream } = next_terminal_event(&mut t).await else {
        panic!("expected the terminal to open");
    };
    assert_eq!((id, opened), (5, session));
    let mut stream = stream.take().expect("the first take gets the stream");
    stream.writer.write_all(b"hi").await.unwrap();
    let mut received = [0u8; 2];
    stream.reader.read_exact(&mut received).await.unwrap();
    assert_eq!(&received, b"hi");
}

#[tokio::test]
async fn opening_a_terminal_on_a_filesystem_without_shells_fails() {
    let mut t = test_engine();
    let (session, _fs) = t.add_session("srv");

    t.engine.handle_command(Command::OpenTerminal { id: 6, session, size: SIZE });

    let Event::TerminalOpenFailed { id, message } = next_terminal_event(&mut t).await else {
        panic!("expected a failure");
    };
    assert_eq!(id, 6);
    assert!(!message.to_string().is_empty());
}

#[tokio::test]
async fn opening_a_terminal_on_a_missing_session_fails() {
    let mut t = test_engine();

    t.engine.handle_command(Command::OpenTerminal { id: 7, session: 99, size: SIZE });

    assert!(matches!(next_terminal_event(&mut t).await, Event::TerminalOpenFailed { id: 7, .. }));
}

#[tokio::test]
async fn session_capabilities_report_embedded_shell_support() {
    let mut with = test_engine();
    let session = with.add_session_with("srv", Arc::new(FakeFs::new().with_shell()));
    let mut without = test_engine();
    let (plain, _fs) = without.add_session("srv");

    with.engine.emit_capabilities(session);
    without.engine.emit_capabilities(plain);

    let embedded = |events: Vec<Event>| {
        events.into_iter().find_map(|event| match event {
            Event::SessionCapabilities { embedded_shell, .. } => Some(embedded_shell),
            _ => None,
        })
    };
    assert_eq!(embedded(with.drain()), Some(true));
    assert_eq!(embedded(without.drain()), Some(false));
}

fn containers_answer(access: &'static str) -> Arc<FakeRunner> {
    let runner = FakeRunner::new();
    runner.respond_with(move |input| {
        let start = input.find("@@").expect("a token") + 2;
        let t = &input[start..start + input[start..].find(':').unwrap()];
        let rows = "aaa\tweb\tnginx\trunning\tUp\t\t\"\"\nbbb\tjob\talpine\texited\tExited\t\t\"\"\n";
        let text = format!("@@{t}:os\nLinux\n@@{t}:access\n{access}\n@@{t}:containers\n{rows}@@{t}:end\n");
        Ok(CommandOutput { stdout: text.into_bytes(), stderr: Vec::new(), status: Some(0) })
    });
    runner
}

async fn listed_session(t: &mut TestEngine, fs: Arc<FakeFs>) -> u64 {
    let session = t.add_session_with("srv", fs);
    t.engine.handle_command(Command::StartContainers { session });
    let internal = t.internal.recv().await.unwrap();
    t.engine.handle_internal(internal);
    t.drain();
    session
}

fn container_shell(t: &mut TestEngine, id: u64, session: u64, container: &str) {
    let container = ContainerRef::new(container).unwrap();
    t.engine.handle_command(Command::OpenContainerShell { id, session, container, size: SIZE });
}

#[tokio::test]
async fn a_container_shell_runs_docker_exec_in_a_terminal() {
    for (access, wanted) in [("direct", "docker exec -it aaa sh"), ("sudo", "sudo docker exec -it aaa sh")] {
        let mut t = test_engine();
        let fs = Arc::new(FakeFs::new().with_shell().with_runner(containers_answer(access)));
        let session = listed_session(&mut t, fs.clone()).await;

        container_shell(&mut t, 8, session, "aaa");

        let Event::TerminalOpened { id, session: opened, stream } = next_terminal_event(&mut t).await else {
            panic!("expected the shell to open");
        };
        assert_eq!((id, opened), (8, session));
        assert!(stream.take().is_some());
        assert_eq!(fs.shell_commands(), [wanted]);
    }
}

#[tokio::test]
async fn a_shell_is_refused_for_an_unlisted_or_stopped_container() {
    let mut t = test_engine();
    let fs = Arc::new(FakeFs::new().with_shell().with_runner(containers_answer("direct")));
    let session = listed_session(&mut t, fs.clone()).await;

    for (id, container, wanted) in [(1, "zzz", "no longer"), (2, "bbb", "job")] {
        container_shell(&mut t, id, session, container);
        let Event::TerminalOpenFailed { id: failed, message } = next_terminal_event(&mut t).await else {
            panic!("expected a refusal");
        };
        assert_eq!(failed, id);
        assert!(message.to_string().contains(wanted), "{message}");
    }
    container_shell(&mut t, 3, 99, "aaa");
    assert!(matches!(next_terminal_event(&mut t).await, Event::TerminalOpenFailed { id: 3, .. }));
    assert!(fs.shell_commands().is_empty());
}

#[tokio::test]
async fn a_container_shell_on_a_connection_without_terminals_says_so() {
    let mut t = test_engine();
    let fs = Arc::new(FakeFs::new().with_runner(containers_answer("direct")));
    let session = listed_session(&mut t, fs).await;

    container_shell(&mut t, 4, session, "aaa");

    let Event::TerminalOpenFailed { id, message } = next_terminal_event(&mut t).await else {
        panic!("expected a failure");
    };
    assert_eq!(id, 4);
    assert!(message.to_string().contains("terminal"), "{message}");
}

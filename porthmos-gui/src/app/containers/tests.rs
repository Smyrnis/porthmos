use porthmos_core::{
    Command, ContainerFilter, ContainerVerb, ContainersState as ContainersEvent, Entry, Event, Location, LogSource,
    Privilege, TerminalId, VfsPath,
};
use tokio::io::AsyncReadExt;

use crate::app::Message;
use crate::containers_view::tests::{details, reference, snapshot};
use crate::drawer::{DrawerView, TerminalSource};
use crate::logs_view::{SourceKind, TabName};
use crate::modal::Modal;
use crate::shortcuts::Action;
use crate::testing::{Harness, shell_pipe};
use crate::view::rail::Rail;
use crate::workspace::{HealthSection, Workspace};

fn connect(harness: &mut Harness, session: u64, name: &str) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: false });
    harness.feed(Event::Listed {
        location: Location::Session(session),
        path: VfsPath::new("/srv"),
        entries: Vec::<Entry>::new(),
    });
}

fn about_containers(sent: Vec<Command>) -> Vec<String> {
    sent.iter()
        .map(|command| format!("{command:?}"))
        .filter(|text| text.contains("Container"))
        .map(|text| text.split(' ').next().unwrap_or_default().to_string())
        .collect()
}

fn watching(harness: &mut Harness, privilege: Privilege) {
    connect(harness, 3, "alpha");
    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    harness.feed(Event::Containers { session: 3, state: ContainersEvent::Snapshot(Box::new(snapshot(privilege))) });
    harness.sent();
}

#[test]
fn the_tab_fetches_when_shown_stops_when_left_and_follows_the_connection() {
    let mut harness = Harness::new();
    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    assert_eq!(harness.app.workspace(), Workspace::Health(HealthSection::Containers));
    assert!(about_containers(harness.sent()).is_empty());

    connect(&mut harness, 3, "alpha");
    assert_eq!(about_containers(harness.sent()), ["StartContainers"]);
    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    harness.press(Message::ContainersFilterChanged("x".into()));
    harness.press(Message::ContainersStatusFilterChanged(ContainerFilter::Stopped));
    assert!(about_containers(harness.sent()).is_empty());

    harness.press(Message::ContainersRefresh);
    assert_eq!(about_containers(harness.sent()), ["RefreshContainers"]);

    harness.press(Message::RailChosen(Rail::Files));
    assert_eq!(about_containers(harness.sent()), ["StopContainers"]);
    harness.press(Message::ContainersRefresh);
    assert!(about_containers(harness.sent()).is_empty());

    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    harness.sent();
    harness.feed(Event::SessionHealth { session: 3, healthy: false });
    assert_eq!(about_containers(harness.sent()), ["StopContainers"]);
    harness.feed(Event::SessionHealth { session: 3, healthy: true });
    assert_eq!(about_containers(harness.sent()), ["StartContainers"]);
}

#[test]
fn selecting_a_row_asks_for_details_and_a_new_list_asks_again() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);

    harness.press(Message::ContainerSelected(reference("aaa")));
    assert_eq!(about_containers(harness.sent()), ["ContainerDetails"]);
    harness.feed(Event::ContainerDetails { session: 3, container: reference("aaa"), details: Ok(Box::new(details())) });
    assert!(harness.app.containers().shown_details().is_some());

    harness.feed(Event::Containers {
        session: 3,
        state: ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Direct))),
    });
    assert_eq!(about_containers(harness.sent()), ["ContainerDetails"]);

    harness.press(Message::ContainerSelected(reference("aaa")));
    assert!(about_containers(harness.sent()).is_empty());
}

#[test]
fn every_action_is_confirmed_with_cancel_as_the_safe_choice() {
    for (id, verb) in [
        ("bbb", ContainerVerb::Start),
        ("aaa", ContainerVerb::Stop),
        ("aaa", ContainerVerb::Restart),
        ("bbb", ContainerVerb::Remove),
    ] {
        let mut harness = Harness::new();
        watching(&mut harness, Privilege::Direct);
        harness.press(Message::ContainerSelected(reference(id)));
        harness.sent();

        harness.press(Message::ContainerActionRequested(verb));
        assert!(harness.sent().is_empty());
        assert!(harness.app.modal().expect("a question").is_risky_to_accept());
        harness.press(Message::ModalDeclined);
        assert!(harness.sent().is_empty());

        harness.press(Message::ContainerActionRequested(verb));
        harness.press(Message::ModalAccepted);
        let sent = harness.sent();
        assert!(
            matches!(
                sent.as_slice(),
                [Command::ContainerAction { session: 3, container, verb: sent }]
                    if container == &reference(id) && *sent == verb
            ),
            "{sent:?}"
        );
    }
}

#[test]
fn an_action_the_state_does_not_allow_opens_nothing() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::ContainerActionRequested(ContainerVerb::Stop));
    harness.press(Message::ContainerSelected(reference("aaa")));
    harness.press(Message::ContainerActionRequested(ContainerVerb::Remove));
    harness.press(Message::ContainerActionRequested(ContainerVerb::Start));
    assert!(harness.app.modal().is_none());
    harness.feed(Event::Containers { session: 3, state: ContainersEvent::Failing("no answer".into()) });
    harness.press(Message::ContainerActionRequested(ContainerVerb::Stop));
    assert!(harness.app.modal().is_none());
}

#[test]
fn the_question_names_the_container_and_sudo_only_when_used() {
    for privilege in [Privilege::Direct, Privilege::Sudo] {
        let mut harness = Harness::new();
        watching(&mut harness, privilege);
        harness.press(Message::ContainerSelected(reference("bbb")));
        harness.press(Message::ContainerActionRequested(ContainerVerb::Remove));
        let Some(Modal::ConfirmContainerAction { name, privilege: asked, .. }) = harness.app.modal() else {
            panic!("a container question");
        };
        assert_eq!((name.as_str(), *asked), ("job", privilege));
        assert_eq!(crate::view::containers::sudo_note(*asked).is_some(), privilege == Privilege::Sudo);
        assert_eq!(crate::view::containers::sudo_line(&harness.app).is_some(), privilege == Privilege::Sudo);
        assert!(crate::view::modal_overlay(&harness.app).is_some());
    }
}

#[test]
fn the_show_containers_action_selects_containers() {
    let mut harness = Harness::new();

    harness.press(Message::ActionRequested(Action::ShowContainers));

    assert_eq!(harness.app.workspace(), Workspace::Health(HealthSection::Containers));
    assert_eq!(Action::ShowContainers.title(), "Show containers");
}

fn log_starts(sent: &[Command]) -> Vec<(u64, LogSource)> {
    sent.iter()
        .filter_map(|command| match command {
            Command::StartLog { session, source, .. } => Some((*session, source.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn logs_opens_a_followed_tab_for_a_listed_container_and_reuses_it() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Sudo);
    harness.press(Message::ContainerLogsRequested);
    assert!(log_starts(&harness.sent()).is_empty());

    harness.press(Message::ContainerSelected(reference("bbb")));
    harness.sent();
    harness.press(Message::ContainerLogsRequested);

    assert_eq!(harness.app.workspace(), Workspace::Logs);
    let expected = LogSource::Container { container: reference("bbb"), privilege: Privilege::Sudo };
    assert_eq!(log_starts(&harness.sent()), [(3, expected)]);

    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    harness
        .feed(Event::Containers { session: 3, state: ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Sudo))) });
    harness.press(Message::ContainerSelected(reference("bbb")));
    harness.sent();
    harness.press(Message::ContainerLogsRequested);
    assert!(log_starts(&harness.sent()).is_empty());
    assert_eq!(harness.app.workspace(), Workspace::Logs);
    assert_eq!(harness.app.log_tabs().tabs().len(), 1);
}

#[test]
fn a_container_log_tab_is_named_after_it_and_its_source_cannot_be_typed_over() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::ContainerSelected(reference("aaa")));
    harness.press(Message::ContainerLogsRequested);
    harness.sent();

    harness.press(Message::LogsKindChosen(SourceKind::File));
    harness.press(Message::LogsPathChanged("/etc/shadow".into()));
    harness.press(Message::LogsUnitChanged("nginx".into()));

    let source = LogSource::Container { container: reference("aaa"), privilege: Privilege::Direct };
    assert_eq!(harness.app.logs().name(), TabName::Container("web".into()));
    assert_eq!(harness.app.logs().source(), Some(source.clone()));
    assert!(!harness.app.logs().is_pristine());
    let _ = crate::view::logs::view(&harness.app);

    harness.press(Message::LogsStopRequested);
    harness.sent();
    harness.press(Message::LogsStartRequested);
    assert_eq!(log_starts(&harness.sent()), [(3, source)]);
}

fn shells(sent: &[Command]) -> Vec<(TerminalId, u64, String)> {
    sent.iter()
        .filter_map(|command| match command {
            Command::OpenContainerShell { id, session, container, .. } => {
                Some((*id, *session, container.as_str().to_string()))
            }
            _ => None,
        })
        .collect()
}

fn open_shell_pane(harness: &mut Harness) -> TerminalId {
    watching(harness, Privilege::Direct);
    harness.press(Message::ContainerSelected(reference("aaa")));
    harness.sent();
    harness.press(Message::ContainerShellRequested);
    let sent = harness.sent();
    let [(id, 3, container)] = &shells(&sent)[..] else { panic!("one shell: {sent:?}") };
    assert_eq!(container, "aaa");
    *id
}

#[tokio::test]
async fn shell_opens_a_terminal_tab_for_a_running_container_only() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    for stopped in ["bbb", "ccc"] {
        harness.press(Message::ContainerSelected(reference(stopped)));
        harness.sent();
        harness.press(Message::ContainerShellRequested);
        assert!(shells(&harness.sent()).is_empty(), "{stopped}");
    }

    let mut harness = Harness::new();
    let id = open_shell_pane(&mut harness);
    assert_eq!(harness.app.drawer().view, DrawerView::Terminals);
    assert!(harness.app.drawer().open && harness.app.drawer().focused);

    let (stream, _end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: porthmos_core::Handover::new(stream) });
    assert_eq!(harness.app.drawer().active_pane().map(|pane| pane.source), Some(TerminalSource::Remote(3)));
}

#[tokio::test]
async fn a_new_tab_or_split_from_a_container_shell_is_an_ordinary_shell() {
    let mut harness = Harness::new();
    let id = open_shell_pane(&mut harness);
    let (stream, mut end) = shell_pipe();
    harness.feed(Event::TerminalOpened { id, session: 3, stream: porthmos_core::Handover::new(stream) });
    harness.sent();

    harness.press(Message::TerminalNewTab);
    let sent = harness.sent();
    assert!(matches!(sent.as_slice(), [Command::OpenTerminal { session: 3, .. }]), "{sent:?}");
    let mut typed = [0u8; 1];
    let read = tokio::time::timeout(std::time::Duration::from_millis(300), end.from_client.read(&mut typed)).await;
    assert!(read.is_err(), "no cd is typed into a container");
}

#[tokio::test]
async fn a_container_shell_opens_a_terminal_and_keeps_containers_on_screen() {
    let mut harness = Harness::new();

    open_shell_pane(&mut harness);

    assert_eq!(harness.app.workspace(), Workspace::Health(HealthSection::Containers));
    assert_eq!(harness.app.bottom_view(), Some(DrawerView::Terminals));
}

#[test]
fn view_logs_from_containers_selects_logs() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::ContainerSelected(reference("aaa")));

    harness.press(Message::ContainerLogsRequested);

    assert_eq!(harness.app.workspace(), Workspace::Logs);
}

#[test]
fn prune_is_confirmed_and_a_typed_image_is_checked_before_it_is_pulled() {
    use porthmos_core::{DockerTask, ResourceKind, ResourceList};

    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::DockerViewChosen(Some(ResourceKind::Images)));
    harness.feed(Event::Docker {
        session: 3,
        kind: ResourceKind::Images,
        list: Ok(Box::new(ResourceList { kind: ResourceKind::Images, rows: Vec::new(), privilege: Privilege::Direct })),
    });
    harness.sent();

    harness.press(Message::DockerPruneRequested);
    assert!(harness.sent().is_empty());
    harness.press(Message::ModalAccepted);
    assert!(matches!(
        harness.sent().as_slice(),
        [Command::DockerTask { session: 3, task: DockerTask::Prune(ResourceKind::Images) }]
    ));

    harness.press(Message::DockerInputRequested);
    harness.press(Message::ModalTyped("-a".into()));
    harness.press(Message::ModalAccepted);
    assert!(harness.sent().is_empty());
    harness.press(Message::ModalTyped("nginx:latest".into()));
    harness.press(Message::ModalAccepted);
    assert!(matches!(
        harness.sent().as_slice(),
        [Command::DockerTask { task: DockerTask::Pull(image), .. }] if image.as_str() == "nginx:latest"
    ));
}

#[test]
fn files_are_asked_for_a_running_container_and_open_on_the_files_page() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::ContainerFilesRequested);
    assert!(about_containers(harness.sent()).is_empty());

    harness.press(Message::ContainerSelected(reference("aaa")));
    harness.sent();
    harness.press(Message::ContainerFilesRequested);
    assert_eq!(about_containers(harness.sent()), ["OpenContainerFiles"]);

    harness.feed(Event::Connected { session: 4, name: "web @ alpha".to_string(), shell_available: false });
    harness.feed(Event::ContainerFilesOpened { session: 4 });
    assert_eq!(harness.app.workspace(), Workspace::Files);
}

#[test]
fn stats_are_polled_only_while_the_container_list_is_shown() {
    let mut harness = Harness::new();
    watching(&mut harness, Privilege::Direct);
    harness.press(Message::ContainerStatsTick);
    assert_eq!(about_containers(harness.sent()), ["ContainerStats"]);

    harness.press(Message::DockerViewChosen(Some(porthmos_core::ResourceKind::Images)));
    harness.sent();
    harness.press(Message::ContainerStatsTick);
    assert!(about_containers(harness.sent()).is_empty());

    harness.press(Message::RailChosen(Rail::Files));
    harness.sent();
    harness.press(Message::ContainerStatsTick);
    assert!(about_containers(harness.sent()).is_empty());
}

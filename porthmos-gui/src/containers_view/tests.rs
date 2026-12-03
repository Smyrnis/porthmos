use porthmos_core::{
    Container, ContainerDetails, ContainerRef, ContainerState, ContainerVerb, ContainersSnapshot,
    ContainersState as ContainersEvent, Privilege,
};

use super::*;

pub(crate) fn reference(text: &str) -> ContainerRef {
    ContainerRef::new(text).unwrap()
}

pub(crate) fn container(id: &str, name: &str, state: ContainerState) -> Container {
    Container {
        id: reference(id),
        name: name.into(),
        image: format!("{name}:1"),
        state,
        status: "Up 2 hours".into(),
        ports: "0.0.0.0:80->80/tcp".into(),
        project: None,
    }
}

pub(crate) fn snapshot(privilege: Privilege) -> ContainersSnapshot {
    ContainersSnapshot {
        containers: vec![
            container("aaa", "web", ContainerState::Running),
            container("bbb", "job", ContainerState::Exited),
            container("ccc", "held", ContainerState::Paused),
        ],
        privilege,
    }
}

pub(crate) fn details() -> ContainerDetails {
    ContainerDetails {
        image: "web:1".into(),
        created: "2026-09-01".into(),
        state: ContainerState::Running,
        exit_code: Some(0),
        restart_policy: "always".into(),
        command: "nginx -g daemon".into(),
        ports: vec!["80/tcp -> 0.0.0.0:80".into()],
        mounts: vec!["volume /v -> /data".into()],
        networks: vec!["shop_default".into()],
        project: Some("shop".into()),
        service: Some("web".into()),
        env_names: vec!["PATH".into(), "TOKEN".into()],
    }
}

fn loaded() -> ContainersState {
    let mut state = ContainersState::default();
    state.begin(3);
    state.apply(3, ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Direct))));
    state
}

#[test]
fn selecting_asks_for_details_and_selecting_again_clears() {
    let mut state = loaded();
    assert_eq!(state.select(reference("aaa")), Some(reference("aaa")));
    assert_eq!(state.select(reference("aaa")), None);
    assert!(state.selected.is_none());
}

#[test]
fn only_the_selected_containers_details_are_kept() {
    let mut state = loaded();
    state.select(reference("aaa"));
    state.details_arrived(3, reference("bbb"), Ok(Box::new(details())));
    assert!(state.shown_details().is_none());
    state.details_arrived(9, reference("aaa"), Ok(Box::new(details())));
    assert!(state.shown_details().is_none());
    state.details_arrived(3, reference("aaa"), Ok(Box::new(details())));
    assert!(matches!(state.shown_details(), Some(Ok(_))));
    state.select(reference("bbb"));
    assert!(state.shown_details().is_none());
}

#[test]
fn a_new_list_asks_again_for_the_selected_container_and_forgets_a_gone_one() {
    let mut state = loaded();
    state.select(reference("aaa"));
    state.details_arrived(3, reference("aaa"), Ok(Box::new(details())));
    let again = state.apply(3, ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Direct))));
    assert_eq!(again, Some(reference("aaa")));
    assert!(state.shown_details().is_some());

    let mut smaller = snapshot(Privilege::Direct);
    smaller.containers.remove(0);
    assert_eq!(state.apply(3, ContainersEvent::Snapshot(Box::new(smaller))), None);
    assert!(state.selected.is_none());
    assert!(state.shown_details().is_none());
}

#[test]
fn a_failure_keeps_the_last_list_and_blocks_the_actions() {
    let mut state = loaded();
    state.select(reference("aaa"));
    assert_eq!(state.apply(3, ContainersEvent::Failing("no answer".into())), None);
    assert_eq!(state.snapshot().map(|snapshot| snapshot.containers.len()), Some(3));
    assert!(action_blocked(&state, ContainerVerb::Stop).is_some());
    state.apply(3, ContainersEvent::Unavailable("Docker isn't running".into()));
    assert!(state.snapshot().is_none());
}

#[test]
fn buttons_are_enabled_by_the_selected_state() {
    let mut state = loaded();
    let all = [ContainerVerb::Start, ContainerVerb::Stop, ContainerVerb::Restart, ContainerVerb::Remove];
    let allowed = |state: &ContainersState| -> Vec<ContainerVerb> {
        all.into_iter().filter(|&verb| action_blocked(state, verb).is_none()).collect()
    };
    assert!(allowed(&state).is_empty());
    state.select(reference("aaa"));
    assert_eq!(allowed(&state), [ContainerVerb::Stop, ContainerVerb::Restart]);
    state.select(reference("bbb"));
    assert_eq!(allowed(&state), [ContainerVerb::Start, ContainerVerb::Remove]);
    state.select(reference("ccc"));
    assert_eq!(allowed(&state), [ContainerVerb::Stop]);
}

#[test]
fn rows_show_name_image_state_status_and_ports_cut_to_their_columns() {
    let mut long = container("aaa", &"n".repeat(300), ContainerState::Running);
    long.status = "bad\u{202e}\nstatus".into();
    let cells = row_cells(&long);
    assert!(cells[0].ends_with('\u{2026}') && cells[0].chars().count() <= NAME_CELLS, "{}", cells[0]);
    assert!(cells[1].chars().count() <= IMAGE_CELLS);
    assert_eq!(cells[2], "running");
    assert!(!cells[3].contains('\u{202e}') && !cells[3].contains('\n'), "{}", cells[3]);
    assert_eq!(cells[4], "0.0.0.0:80->80/tcp");
}

#[test]
fn every_state_has_its_own_word() {
    use ContainerState::*;
    let mut words: Vec<String> =
        [Running, Paused, Restarting, Created, Exited, Dead, Removing, Other].into_iter().map(state_text).collect();
    assert!(words.iter().all(|word| !word.contains("gui.")), "{words:?}");
    words.sort();
    words.dedup();
    assert_eq!(words.len(), 8);
}

#[test]
fn the_detail_lines_name_every_field_and_only_environment_names() {
    let lines = detail_lines(&details());
    let text = lines.iter().map(|(label, value)| format!("{label}={value}\n")).collect::<String>();
    for wanted in [
        "web:1",
        "2026-09-01",
        "running",
        "always",
        "nginx -g daemon",
        "80/tcp -> 0.0.0.0:80",
        "volume /v -> /data",
        "shop_default",
        "shop / web",
        "PATH, TOKEN",
    ] {
        assert!(text.contains(wanted), "{wanted} in {text}");
    }
    assert!(!text.contains("gui."), "{text}");
}

#[test]
fn details_are_not_said_to_be_loading_while_the_tab_is_failing() {
    let mut state = loaded();
    state.select(reference("aaa"));
    assert!(detail_placeholder(&state).contains("Reading"));
    state.apply(3, ContainersEvent::Failing("no answer".into()));
    state.select(reference("bbb"));
    assert!(detail_placeholder(&state).contains("retry first"));
}

#[test]
fn a_container_that_never_ran_has_no_exit_code() {
    let mut never = details();
    never.state = ContainerState::Created;
    let exit = porthmos_core::i18n::text("gui.containers.detail_exit_code");
    assert!(detail_lines(&never).iter().all(|(label, _)| label != &exit));
    never.state = ContainerState::Exited;
    assert!(detail_lines(&never).iter().any(|(label, _)| label == &exit));
}

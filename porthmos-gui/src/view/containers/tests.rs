use porthmos_core::{
    ContainerFilter, ContainerVerb, ContainersSnapshot, ContainersState as ContainersEvent, Event, Location, Privilege,
};

use super::*;
use crate::app::Message;
use crate::containers_view::tests::{details, reference, snapshot};
use crate::testing::Harness;
use crate::workspace::HealthSection;

fn connect(harness: &mut Harness, session: u64, name: &str) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: false });
    harness.feed(Event::Listed {
        location: Location::Session(session),
        path: porthmos_core::VfsPath::new("/"),
        entries: Vec::new(),
    });
}

fn shown_in(harness: &mut Harness, state: Option<ContainersEvent>) {
    if let Some(state) = state {
        harness.feed(Event::Containers { session: 3, state });
    }
    let _ = view(&harness.app);
}

#[test]
fn the_tab_builds_in_every_state() {
    let mut harness = Harness::new();
    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    shown_in(&mut harness, None);

    connect(&mut harness, 3, "alpha");
    shown_in(&mut harness, None);
    for status in [ContainerFilter::All, ContainerFilter::Running, ContainerFilter::Stopped] {
        harness.press(Message::ContainersStatusFilterChanged(status));
        shown_in(&mut harness, Some(ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Sudo)))));
        shown_in(&mut harness, Some(ContainersEvent::Failing("no answer".into())));
        shown_in(&mut harness, Some(ContainersEvent::Unavailable("Docker isn't running".into())));
        shown_in(&mut harness, Some(ContainersEvent::Failing("no answer".into())));
    }
    harness.press(Message::ContainersFilterChanged("nothing matches this".into()));
    let empty = ContainersSnapshot { containers: vec![], privilege: Privilege::Direct };
    shown_in(&mut harness, Some(ContainersEvent::Snapshot(Box::new(empty))));
}

#[test]
fn the_details_build_while_reading_when_read_and_when_they_fail() {
    let mut harness = Harness::new();
    connect(&mut harness, 3, "alpha");
    harness.press(Message::HealthSectionChosen(HealthSection::Containers));
    shown_in(&mut harness, Some(ContainersEvent::Snapshot(Box::new(snapshot(Privilege::Direct)))));
    harness.press(Message::ContainerSelected(reference("aaa")));
    shown_in(&mut harness, None);
    harness.feed(Event::ContainerDetails { session: 3, container: reference("aaa"), details: Ok(Box::new(details())) });
    shown_in(&mut harness, None);
    harness.feed(Event::ContainerDetails {
        session: 3,
        container: reference("aaa"),
        details: Err("Couldn't read the details of web".into()),
    });
    shown_in(&mut harness, None);
}

#[test]
fn the_remove_question_says_what_is_lost_and_kept() {
    let asked = question(ContainerVerb::Remove, "job");
    assert!(asked.contains("job") && asked.contains("are lost") && asked.contains("Volumes are kept"), "{asked}");
    let mut seen: Vec<String> =
        [ContainerVerb::Start, ContainerVerb::Stop, ContainerVerb::Restart, ContainerVerb::Remove]
            .into_iter()
            .flat_map(|verb| [title(verb), question(verb, "job")])
            .collect();
    assert!(seen.iter().all(|text| !text.contains("gui.")), "{seen:?}");
    seen.dedup();
    assert_eq!(seen.len(), 8);
    assert!(!question(ContainerVerb::Stop, "a\u{202e}b").contains('\u{202e}'));
}

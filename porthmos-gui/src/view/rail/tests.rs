use super::Rail;
use crate::workspace::{HealthSection, Workspace};

#[test]
fn the_rail_has_settings_last_and_marks_one_view_active() {
    assert_eq!(Rail::ALL.len(), 10);
    assert_eq!(Rail::ALL.last(), Some(&Rail::Settings));
    for view in [
        Workspace::Files,
        Workspace::Connections,
        Workspace::Health(HealthSection::Overview),
        Workspace::Health(HealthSection::Ports),
        Workspace::Logs,
        Workspace::Keys,
        Workspace::Snippets,
        Workspace::Audit,
        Workspace::Settings,
    ] {
        let marked = Rail::ALL.iter().filter(|rail| rail.shows(view)).count();
        assert_eq!(marked, 1, "{view:?}");
    }
}

#[test]
fn every_rail_item_has_a_title() {
    for rail in Rail::ALL {
        assert!(!rail.title().is_empty() && !rail.title().starts_with("gui."), "{rail:?}");
    }
}

#[test]
fn no_rail_item_is_marked_while_search_is_shown() {
    assert!(Rail::ALL.iter().all(|rail| rail.view() != Some(Workspace::Search)));
}

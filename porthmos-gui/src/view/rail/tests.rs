use super::{Rail, initials};
use crate::workspace::{HealthSection, Workspace};

#[test]
fn every_view_belongs_to_one_place_on_the_strip() {
    for (view, place) in [
        (Workspace::Files, Rail::Files),
        (Workspace::Connections, Rail::Connections),
        (Workspace::Tunnels, Rail::Connections),
        (Workspace::Keys, Rail::Connections),
        (Workspace::Health(HealthSection::Ports), Rail::Server),
        (Workspace::Logs, Rail::Server),
        (Workspace::Snippets, Rail::Server),
        (Workspace::Transfers, Rail::Activity),
        (Workspace::Audit, Rail::Activity),
        (Workspace::Settings, Rail::Settings),
    ] {
        assert_eq!(Rail::of(view), Some(place), "{view:?}");
    }
    assert_eq!(Rail::of(Workspace::Search), None);
}

#[test]
fn every_rail_item_has_a_title() {
    for rail in Rail::ALL {
        assert!(!rail.title().is_empty() && !rail.title().starts_with("gui."), "{rail:?}");
    }
}

#[test]
fn a_connection_square_shows_two_letters_of_its_name() {
    assert_eq!(initials("web-prod"), "WP");
    assert_eq!(initials("api staging eu"), "AS");
    assert_eq!(initials("nas"), "NA");
    assert_eq!(initials("αρχείο"), "ΑΡ");
    assert_eq!(initials("x"), "X");
    assert_eq!(initials("--"), "--");
}

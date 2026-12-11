use super::*;

const ALL: [Workspace; 11] = [
    Workspace::Files,
    Workspace::Connections,
    Workspace::Tunnels,
    Workspace::Transfers,
    Workspace::Health(HealthSection::Overview),
    Workspace::Logs,
    Workspace::Keys,
    Workspace::Snippets,
    Workspace::Audit,
    Workspace::Settings,
    Workspace::Search,
];

#[test]
fn only_files_shows_files_and_it_is_the_default() {
    assert_eq!(Workspace::default(), Workspace::Files);
    for view in ALL {
        assert_eq!(view.shows_files(), view == Workspace::Files, "{view:?}");
    }
}

#[test]
fn connection_tabs_show_where_a_connection_matters() {
    for view in ALL {
        let bare = matches!(
            view,
            Workspace::Audit
                | Workspace::Connections
                | Workspace::Tunnels
                | Workspace::Transfers
                | Workspace::Settings
                | Workspace::Search
        );
        assert_eq!(view.shows_bottom_panel(), !bare, "{view:?}");
    }
}

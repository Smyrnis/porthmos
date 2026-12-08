use super::*;
use crate::geometry::SideWish;

const ALL: [Workspace; 9] = [
    Workspace::Files,
    Workspace::Connections,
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
        let bare = matches!(view, Workspace::Audit | Workspace::Connections | Workspace::Settings | Workspace::Search);
        assert_eq!(view.shows_tabs(), !bare, "{view:?}");
    }
}

#[test]
fn three_views_need_the_side_panel_and_the_rest_follow_the_wish() {
    for view in ALL {
        let needs = matches!(view, Workspace::Connections | Workspace::Health(_) | Workspace::Settings);
        let (wanted, unwanted) =
            if needs { (SideWish::Required, SideWish::Required) } else { (SideWish::Shown, SideWish::Hidden) };
        assert_eq!(view.side_wish(true), wanted, "{view:?}");
        assert_eq!(view.side_wish(false), unwanted, "{view:?}");
    }
}

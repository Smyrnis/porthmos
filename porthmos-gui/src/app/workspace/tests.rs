use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::{Point, Size};
use porthmos_core::{Command, Location};

use crate::app::tests::drop_ready;
use crate::app::{Message, PanelSide};
use crate::geometry::SideWish;
use crate::native::DesktopEvent;
use crate::shortcuts::{Action, KeyPress};
use crate::testing::Harness;
use crate::view::rail::Rail;
use crate::workspace::{HealthSection, Workspace};

fn elsewhere(view: Workspace) -> Harness {
    let mut harness = Harness::new();
    drop_ready(&mut harness, &["a"]);
    harness.app.set_workspace(view);
    harness.press(Message::DesktopDropFlush);
    harness.sent();
    harness
}

#[test]
fn the_app_starts_on_files_with_the_side_panel_wanted() {
    let harness = Harness::new();

    assert_eq!(harness.app.workspace(), Workspace::Files);
    assert!(harness.app.side_wanted());
    assert!(harness.app.frame().side > 0.0);
}

#[test]
fn file_actions_do_nothing_while_the_files_are_not_on_screen() {
    let mut harness = elsewhere(Workspace::Settings);

    for action in [Action::NewFolder, Action::Delete, Action::Copy, Action::Refresh] {
        harness.press(Message::ActionRequested(action));
    }

    assert!(harness.app.modal().is_none());
    assert!(harness.app.dialog().is_none());
    assert!(harness.sent().is_empty());
}

#[test]
fn a_desktop_drop_outside_files_uploads_nothing() {
    for view in [Workspace::Health(HealthSection::Overview), Workspace::Logs] {
        let mut harness = elsewhere(view);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("dropped");
        std::fs::write(&file, b"x").unwrap();
        let frame = harness.app.frame();
        let over_remote = Point::new(frame.workspace.x + frame.workspace.width - 100.0, 150.0);

        for at in [Some(over_remote), None] {
            harness.press(Message::Desktop(DesktopEvent::Dropped { paths: vec![file.clone()], at }));
            harness.press(Message::DesktopDropFlush);
        }

        assert!(harness.sent().is_empty(), "{view:?}");
    }
}

#[test]
fn escape_returns_to_files() {
    let mut harness = elsewhere(Workspace::Logs);
    let key = Key::Named(Named::Escape);

    harness.press(Message::KeyPressed(KeyPress {
        key: key.clone(),
        modified_key: key,
        modifiers: Modifiers::empty(),
        text: None,
    }));

    assert_eq!(harness.app.workspace(), Workspace::Files);
}

#[test]
fn toggling_the_agent_in_a_narrow_window_says_how_wide_it_must_be() {
    let mut harness = Harness::new();
    harness.resize(Size::new(900.0, 700.0));

    harness.press(Message::AgentToggled);

    assert!(!harness.app.agent_open());
    let notice = harness.app.notices().last().expect("a notice").message.to_string();
    assert!(notice.contains("1040"), "{notice}");
}

#[test]
fn the_side_toggle_hides_the_panel_but_not_where_a_view_needs_it() {
    let mut harness = Harness::new();

    harness.press(Message::SideToggled);
    assert!(!harness.app.side_wanted());
    assert_eq!(harness.app.frame().side, 0.0);

    harness.app.set_workspace(Workspace::Settings);
    assert_eq!(harness.app.workspace().side_wish(harness.app.side_wanted()), SideWish::Required);
    assert!(harness.app.frame().side > 0.0);
}

#[test]
fn the_bottom_toggle_opens_and_closes_the_bottom_panel() {
    let mut harness = Harness::new();

    harness.press(Message::BottomToggled);
    assert!(harness.app.drawer().open);

    harness.press(Message::BottomToggled);
    assert!(!harness.app.drawer().open);
}

#[test]
fn a_rail_choice_for_the_bottom_panel_stays_on_a_view_that_can_show_it() {
    for (from, lands) in [(Workspace::Logs, Workspace::Logs), (Workspace::Connections, Workspace::Files)] {
        let mut harness = elsewhere(from);

        harness.press(Message::RailChosen(Rail::Tunnels));

        assert_eq!(harness.app.workspace(), lands);
        assert!(harness.app.drawer().open);
        assert_eq!(harness.app.drawer().view, crate::drawer::DrawerView::Tunnels);
    }
}

#[test]
fn the_files_rail_icon_and_action_return_to_files() {
    for message in [Message::RailChosen(Rail::Files), Message::ActionRequested(Action::ShowFiles)] {
        let mut harness = elsewhere(Workspace::Logs);

        harness.press(message);

        assert_eq!(harness.app.workspace(), Workspace::Files);
    }
}

#[test]
fn a_path_bar_button_acts_on_its_own_panel() {
    let mut harness = Harness::new();
    drop_ready(&mut harness, &["a"]);
    assert_eq!(harness.app.active_side(), PanelSide::Local);

    harness.press(Message::PanelActionPressed(PanelSide::Remote, Action::Refresh));

    assert_eq!(harness.app.active_side(), PanelSide::Remote);
    let listed = harness.sent();
    assert!(matches!(listed.as_slice(), [Command::List { location: Location::Session(1), .. }]), "{listed:?}");
}

#[tokio::test]
async fn a_new_terminal_is_never_opened_off_screen() {
    for (view, after) in [(Workspace::Connections, Workspace::Files), (Workspace::Snippets, Workspace::Snippets)] {
        let mut harness = Harness::new();
        harness.app.set_workspace(view);

        harness.press(Message::ActionRequested(crate::shortcuts::Action::Terminal));

        assert_eq!(harness.app.workspace(), after);
        assert!(harness.app.drawer().open);
    }
}

#[test]
fn a_desktop_hover_outside_files_offers_no_upload() {
    let mut harness = elsewhere(Workspace::Logs);

    harness.press(Message::Desktop(DesktopEvent::Hover(vec![std::path::PathBuf::from("/x/a")])));

    assert!(harness.app.drag_hint().is_none());
}

#[test]
fn escape_used_by_a_field_does_not_leave_a_tool_view() {
    let escape = || {
        let key = Key::Named(Named::Escape);
        KeyPress { key: key.clone(), modified_key: key, modifiers: Modifiers::empty(), text: None }
    };
    let mut harness = elsewhere(Workspace::Logs);
    let window = harness.main_id();

    harness.press(Message::CapturedEscape(window, escape()));
    assert_eq!(harness.app.workspace(), Workspace::Logs);

    harness.press(Message::WindowKey(window, escape()));
    assert_eq!(harness.app.workspace(), Workspace::Files);

    let mut settings = elsewhere(Workspace::Files);
    settings.app.open_settings().units();
    let window = settings.main_id();
    settings.press(Message::CapturedEscape(window, escape()));
    assert_eq!(settings.app.workspace(), Workspace::Files);
}

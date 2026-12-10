use iced::Size;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use porthmos_core::profiles::{ConnectionEntry, ConnectionSource};
use porthmos_core::{Command, Entry, Event, Location, VfsPath};

use crate::geometry::ROW_HEIGHT;
use crate::menus::MoreItem;
use crate::modal::Modal;
use crate::palette::{PaletteState, Target};
use crate::shortcuts::{Action, KeyPress};
use crate::testing::Harness;
use crate::tools::Tool;
use crate::view::tools::list_height;

use super::super::*;

fn press(harness: &mut Harness, key: Key, modifiers: Modifiers) {
    let text = match &key {
        Key::Character(text) => Some(text.to_string()),
        _ => None,
    };
    harness.press(Message::KeyPressed(KeyPress { key: key.clone(), modified_key: key, modifiers, text }));
}

fn named(harness: &mut Harness, key: Named) {
    press(harness, Key::Named(key), Modifiers::empty());
}

fn ctrl(harness: &mut Harness, character: &str) {
    press(harness, Key::Character(character.into()), Modifiers::CTRL);
}

fn profile(name: &str) -> ConnectionEntry {
    ConnectionEntry {
        environment: None,
        local_model_only: false,
        name: name.to_string(),
        protocol: "sftp".to_string(),
        host: "h".to_string(),
        port: 22,
        username: "u".to_string(),
        password: None,
        options: Default::default(),
        group: None,
        tags: Vec::new(),
        saved_password: false,
        in_keyring: Vec::new(),
        source: ConnectionSource::Profile,
        color: None,
        policy: Default::default(),
    }
}

fn file(folder: &VfsPath, name: &str) -> Entry {
    Entry { name: name.to_string(), path: folder.join(name), ..Entry::default() }
}

fn folder(parent: &VfsPath, name: &str) -> Entry {
    Entry { is_dir: true, ..file(parent, name) }
}

fn list_local(harness: &mut Harness, entries: Vec<Entry>) {
    let path = harness.start_folder();
    harness.feed(Event::Listed { location: Location::Local, path, entries });
}

fn connect(harness: &mut Harness, session: u64, name: &str, shell: bool) {
    harness.feed(Event::Connected { session, name: name.to_string(), shell_available: shell });
}

fn list_session(harness: &mut Harness, session: u64, entries: Vec<Entry>) {
    harness.feed(Event::Listed { location: Location::Session(session), path: VfsPath::new("/srv"), entries });
}

fn open(harness: &mut Harness) {
    ctrl(harness, "p");
    harness.sent();
}

fn typed(harness: &mut Harness, text: &str) {
    harness.press(Message::PaletteTyped(text.to_string()));
}

fn state(harness: &Harness) -> &PaletteState {
    match harness.app.tool() {
        Some(Tool::Palette(state)) => state,
        other => panic!("expected the palette, got {other:?}"),
    }
}

fn labels(harness: &Harness) -> Vec<String> {
    state(harness).hits().iter().map(|entry| entry.label.clone()).collect()
}

fn hints(harness: &Harness) -> Vec<Option<String>> {
    state(harness).hits().iter().map(|entry| entry.hint.clone()).collect()
}

fn palette_open(harness: &Harness) -> bool {
    matches!(harness.app.tool(), Some(Tool::Palette(_)))
}

#[test]
fn ctrl_p_opens_the_palette_with_commands_and_hosts() {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![profile("alpha")]));
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "notes.txt")]);
    harness.sent();

    ctrl(&mut harness, "p");

    let shown = labels(&harness);
    assert!(shown.contains(&"Search…".to_string()), "{shown:?}");
    assert!(shown.contains(&"Connect alpha".to_string()), "{shown:?}");
    assert!(!shown.contains(&"notes.txt".to_string()), "{shown:?}");
    assert_eq!(state(&harness).query(), "");
    assert_eq!(harness.sent(), [Command::ListProfiles]);
}

#[test]
fn profiles_arriving_while_the_palette_is_open_add_the_hosts_and_keep_the_query() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, "@alp");
    assert!(labels(&harness).is_empty());

    harness.feed(Event::Profiles(vec![profile("alpha"), profile("beta")]));

    assert_eq!(labels(&harness), ["Connect alpha"]);
    assert_eq!(state(&harness).query(), "@alp");
}

#[test]
fn profiles_arriving_while_the_palette_is_closed_do_not_open_it() {
    let mut harness = Harness::new();

    harness.feed(Event::Profiles(vec![profile("alpha")]));

    assert!(harness.app.tool().is_none());
}

#[test]
fn profiles_arriving_while_another_tool_is_open_leave_it_alone() {
    let mut harness = Harness::new();
    harness.press(Message::ActionRequested(Action::Search));

    harness.feed(Event::Profiles(vec![profile("alpha")]));

    assert!(harness.app.search_state().is_some());
}

#[test]
fn ctrl_p_is_ignored_behind_a_modal() {
    let mut harness = Harness::new();
    named(&mut harness, Named::F7);
    assert!(matches!(harness.app.modal(), Some(Modal::NewFolder { .. })));

    ctrl(&mut harness, "p");
    harness.press(Message::ActionRequested(Action::Palette));
    harness.press(Message::MoreItemChosen(MoreItem::Palette));

    assert!(harness.app.tool().is_none());
}

#[test]
fn ctrl_p_again_closes_it() {
    let mut harness = Harness::new();
    open(&mut harness);

    ctrl(&mut harness, "p");

    assert!(harness.app.tool().is_none());
}

#[test]
fn escape_closes_it() {
    let mut harness = Harness::new();
    open(&mut harness);

    named(&mut harness, Named::Escape);

    assert!(harness.app.tool().is_none());
}

#[test]
fn typing_filters_the_list_and_selects_the_first_hit() {
    let mut harness = Harness::new();
    open(&mut harness);
    harness.press(Message::PaletteRowPressed(3));

    typed(&mut harness, "hist");

    assert_eq!(labels(&harness).first().map(String::as_str), Some("Transfer history…"));
    assert_eq!(state(&harness).selected(), 0);
    assert_eq!(state(&harness).query(), "hist");
}

#[test]
fn a_hash_prefix_lists_the_files_of_both_panels() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "a.txt"), folder(&start, "docs")]);
    connect(&mut harness, 1, "alpha", false);
    list_session(&mut harness, 1, vec![file(&VfsPath::new("/srv"), "b.txt")]);
    open(&mut harness);

    typed(&mut harness, "#");

    assert_eq!(labels(&harness), ["docs/", "a.txt", "b.txt"]);
    assert_eq!(hints(&harness), [Some("local".to_string()), Some("local".to_string()), Some("alpha".to_string())]);
}

#[test]
fn file_names_with_control_characters_are_printable_and_one_line() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    let hostile = "bad\nname\u{1b}[31m.txt";
    list_local(&mut harness, vec![file(&start, hostile)]);
    open(&mut harness);

    typed(&mut harness, "#bad");

    assert_eq!(labels(&harness), ["bad?name?[31m.txt"]);
    let selected = state(&harness).selected_entry().expect("a hit");
    assert_eq!(selected.target, Target::File { location: Location::Local, name: hostile.to_string() });
}

#[test]
fn enter_runs_a_command_after_closing_the_palette() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, ">new folder");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert!(matches!(harness.app.modal(), Some(Modal::NewFolder { .. })));
}

#[test]
fn a_command_that_opens_a_tool_replaces_the_palette() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, ">search");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert!(harness.app.search_state().is_some());
}

#[test]
fn the_connection_manager_command_opens_the_manager() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, ">connection manager");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert!(harness.app.manager_open());
    assert!(harness.sent().contains(&Command::ListProfiles));
}

#[test]
fn commands_that_cannot_act_are_not_listed() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "a.txt")]);
    open(&mut harness);
    let without = labels(&harness);
    for missing in ["Edit", "Preview", "Synchronize…", "Copy to other panel", "Rename…"] {
        assert!(!without.contains(&missing.to_string()), "{missing} listed in {without:?}");
    }

    named(&mut harness, Named::Escape);
    connect(&mut harness, 1, "alpha", true);
    list_session(&mut harness, 1, vec![file(&VfsPath::new("/srv"), "b.txt")]);
    harness.press(Message::PanelClicked(PanelSide::Local, 1));
    open(&mut harness);
    let with = labels(&harness);
    assert!(without.contains(&"Open terminal here".to_string()), "{without:?}");

    for present in ["Edit", "Preview", "Synchronize…", "Open terminal here", "Copy to other panel", "Rename…"] {
        assert!(with.contains(&present.to_string()), "{present} missing from {with:?}");
    }
}

#[test]
fn enter_on_a_host_sends_connect() {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![profile("alpha")]));
    open(&mut harness);
    typed(&mut harness, "@alpha");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert_eq!(harness.sent(), [Command::Connect { profile: "alpha".to_string() }]);
}

#[test]
fn enter_on_a_connected_host_disconnect_sends_disconnect() {
    let mut harness = Harness::new();
    connect(&mut harness, 1, "alpha", false);
    harness.sent();
    open(&mut harness);
    typed(&mut harness, "@disconnect");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert_eq!(harness.sent(), [Command::Disconnect { session: 1 }]);
}

#[test]
fn enter_on_a_file_puts_the_cursor_on_it() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "a.txt"), file(&start, "b.txt"), file(&start, "c.txt")]);
    open(&mut harness);
    typed(&mut harness, "#c.txt");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert_eq!(harness.app.active_side(), PanelSide::Local);
    assert_eq!(harness.app.local().panel.cursor_entry().map(|entry| entry.name), Some("c.txt".to_string()));
}

#[test]
fn enter_on_a_file_of_the_connection_shows_that_panel() {
    let mut harness = Harness::new();
    connect(&mut harness, 1, "alpha", false);
    list_session(&mut harness, 1, vec![file(&VfsPath::new("/srv"), "a.txt"), file(&VfsPath::new("/srv"), "b.txt")]);
    harness.press(Message::PanelClicked(PanelSide::Local, 0));
    assert_eq!(harness.app.active_side(), PanelSide::Local);
    open(&mut harness);
    typed(&mut harness, "#b.txt");

    named(&mut harness, Named::Enter);

    assert_eq!(harness.app.active_side(), PanelSide::Remote);
    let panel = harness.app.right_panel().expect("the connection has a panel");
    assert_eq!(panel.cursor_entry().map(|entry| entry.name), Some("b.txt".to_string()));
}

#[test]
fn enter_on_a_file_that_vanished_does_nothing() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "a.txt")]);
    open(&mut harness);
    typed(&mut harness, "#a.txt");
    list_local(&mut harness, Vec::new());

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    assert_eq!(harness.app.local().panel.cursor(), 0);
}

#[test]
fn enter_with_no_hits_does_nothing() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, "zzzzqqqq");

    named(&mut harness, Named::Enter);

    assert!(palette_open(&harness));
    assert!(harness.app.modal().is_none());
    assert!(harness.sent().is_empty());
}

#[test]
fn arrow_page_keys_move_the_selection_and_scroll() {
    let mut harness = Harness::new();
    open(&mut harness);
    let total = state(&harness).hit_count();
    let tool = harness.app.tool().expect("open");
    let page = ((list_height(tool, harness.app.window_size()) / ROW_HEIGHT) as usize).saturating_sub(1).max(1);
    assert!(total > page, "{total} commands should be more than a page of {page}");

    named(&mut harness, Named::ArrowDown);
    assert_eq!(state(&harness).selected(), 1);
    named(&mut harness, Named::ArrowUp);
    named(&mut harness, Named::ArrowUp);
    assert_eq!(state(&harness).selected(), 0);
    named(&mut harness, Named::PageDown);
    assert_eq!(state(&harness).selected(), page);
    named(&mut harness, Named::PageDown);
    named(&mut harness, Named::PageDown);
    assert_eq!(state(&harness).selected(), (3 * page).min(total - 1));
    assert!(harness.app.tool_scroll() > 0.0);
    named(&mut harness, Named::PageUp);
    named(&mut harness, Named::PageUp);
    named(&mut harness, Named::PageUp);
    named(&mut harness, Named::PageUp);
    assert_eq!(state(&harness).selected(), 0);
    assert_eq!(harness.app.tool_scroll(), 0.0);
}

#[test]
fn clicking_selects_and_double_clicking_runs() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.press(Message::PaletteRowPressed(2));
    assert_eq!(state(&harness).selected(), 2);
    assert!(palette_open(&harness));

    typed(&mut harness, ">new folder");
    harness.press(Message::PaletteRowActivated(0));

    assert!(harness.app.tool().is_none());
    assert!(matches!(harness.app.modal(), Some(Modal::NewFolder { .. })));
}

#[test]
fn typing_does_not_fire_panel_shortcuts() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "a.txt"), file(&start, "b.txt")]);
    open(&mut harness);
    let cursor = harness.app.local().panel.cursor();

    for key in ["j", "k", "/", "e", "p", "a"] {
        press(&mut harness, Key::Character(key.into()), Modifiers::empty());
    }
    named(&mut harness, Named::Space);
    named(&mut harness, Named::Backspace);
    named(&mut harness, Named::Delete);
    named(&mut harness, Named::F7);
    named(&mut harness, Named::F5);

    assert!(palette_open(&harness));
    assert!(harness.app.modal().is_none());
    assert_eq!(harness.app.local().panel.cursor(), cursor);
    assert!(harness.sent().is_empty());
}

#[test]
fn hints_show_the_bound_shortcut() {
    let mut harness = Harness::new();
    open(&mut harness);

    let entries = state(&harness).hits();
    let hint_of = |label: &str| entries.iter().find(|entry| entry.label == label).map(|entry| entry.hint.clone());

    assert_eq!(hint_of("Bookmarks…"), Some(Some(crate::shortcuts::platform_label("Ctrl+B"))));
    assert_eq!(hint_of("Search…"), Some(Some(crate::shortcuts::platform_label("Ctrl+F"))));
    assert_eq!(hint_of("Connection manager"), Some(None));
}

#[test]
fn the_more_item_opens_the_palette() {
    let mut harness = Harness::new();
    harness.press(Message::MoreMenuToggled);

    harness.press(Message::MoreItemChosen(MoreItem::Palette));

    assert!(palette_open(&harness));
    assert!(!harness.app.more_open());
}

#[test]
fn fifty_thousand_files_cap_the_hits() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    let entries = (0..50_000).map(|index| file(&start, &format!("file-{index}.txt"))).collect();
    list_local(&mut harness, entries);
    open(&mut harness);

    typed(&mut harness, "#file");

    assert_eq!(state(&harness).hit_count(), crate::palette::MAX_HITS);
    assert_eq!(state(&harness).total_matches(), 50_000);
}

#[test]
fn the_palette_survives_a_window_resize() {
    let mut harness = Harness::new();
    open(&mut harness);

    harness.resize(Size::new(480.0, 320.0));

    assert!(palette_open(&harness));
    assert!(state(&harness).hit_count() > 0);
}

#[tokio::test]
async fn the_terminal_copy_and_paste_commands_need_a_terminal() {
    let mut harness = Harness::new();
    open(&mut harness);
    let without = labels(&harness);
    for missing in ["Copy terminal selection", "Paste into terminal"] {
        assert!(!without.contains(&missing.to_string()), "{missing} listed in {without:?}");
    }
    named(&mut harness, Named::Escape);

    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));

    let with = labels(&harness);
    for present in ["Copy terminal selection", "Paste into terminal"] {
        assert!(with.contains(&present.to_string()), "{present} missing from {with:?}");
    }
}

#[tokio::test]
async fn the_terminal_tab_commands_need_a_terminal_and_stepping_needs_two() {
    let mut harness = Harness::new();
    open(&mut harness);
    let without = labels(&harness);
    for missing in ["Close terminal tab", "Next terminal tab", "Previous terminal tab"] {
        assert!(!without.contains(&missing.to_string()), "{missing} listed in {without:?}");
    }
    assert!(without.contains(&"New terminal tab".to_string()), "{without:?}");
    named(&mut harness, Named::Escape);

    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));
    let one = labels(&harness);
    assert!(one.contains(&"Close terminal tab".to_string()), "{one:?}");
    assert!(!one.contains(&"Next terminal tab".to_string()), "{one:?}");
    named(&mut harness, Named::Escape);

    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));
    let two = labels(&harness);
    for present in ["Next terminal tab", "Previous terminal tab"] {
        assert!(two.contains(&present.to_string()), "{present} missing from {two:?}");
    }
}

#[tokio::test]
async fn the_directory_commands_appear_once_the_terminal_reports_a_folder() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));
    let before = labels(&harness);
    assert!(!before.contains(&"Open terminal folder in file pane".to_string()), "{before:?}");
    assert!(!before.contains(&"Move terminal to file pane folder".to_string()), "{before:?}");
    named(&mut harness, Named::Escape);

    let id = harness.app.drawer().active_pane().unwrap().id;
    harness.press(Message::TerminalEventReceived(
        id,
        porthmos_term::TerminalEvent::WorkingDirectory(porthmos_term::WorkingDirectory {
            host: String::new(),
            path: "/tmp".to_string(),
        }),
    ));
    harness.press(Message::ActionRequested(Action::Palette));

    let after = labels(&harness);
    assert!(after.contains(&"Open terminal folder in file pane".to_string()), "{after:?}");
    assert_eq!(after.contains(&"Move terminal to file pane folder".to_string()), cfg!(not(windows)), "{after:?}");
}

#[tokio::test]
async fn splitting_and_closing_a_pane_need_a_terminal() {
    let mut harness = Harness::new();
    open(&mut harness);
    let without = labels(&harness);
    assert!(!without.contains(&"Close terminal pane".to_string()), "{without:?}");
    assert!(!without.contains(&"Split terminal side by side".to_string()), "{without:?}");
    named(&mut harness, Named::Escape);

    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));

    let with = labels(&harness);
    for present in ["Split terminal side by side", "Split terminal stacked", "Close terminal pane"] {
        assert!(with.contains(&present.to_string()), "{present} missing from {with:?}");
    }
}

#[tokio::test]
async fn the_focus_commands_need_two_panes_in_the_active_tab() {
    let mut harness = Harness::new();
    harness.app.open_embedded_terminal(crate::drawer::TerminalSource::Local);
    harness.press(Message::ActionRequested(Action::Palette));
    let one = labels(&harness);
    assert!(!one.contains(&"Focus terminal pane on the left".to_string()), "{one:?}");
    named(&mut harness, Named::Escape);

    harness.app.split_terminal(crate::drawer::layout::Direction::Right);
    harness.press(Message::ActionRequested(Action::Palette));
    let two = labels(&harness);
    for present in [
        "Focus terminal pane on the left",
        "Focus terminal pane on the right",
        "Focus terminal pane above",
        "Focus terminal pane below",
    ] {
        assert!(two.contains(&present.to_string()), "{present} missing from {two:?}");
    }
}

#[test]
fn the_palette_lists_show_ports() {
    let mut harness = Harness::new();
    open(&mut harness);

    typed(&mut harness, "show ports");

    assert_eq!(labels(&harness).first().map(String::as_str), Some("Show ports"));
}

#[test]
fn the_palette_lists_show_logs() {
    let mut harness = Harness::new();
    open(&mut harness);

    typed(&mut harness, "show logs");

    assert_eq!(labels(&harness).first().map(String::as_str), Some("Show logs"));
}

#[test]
fn the_palette_shows_and_hides_the_agent_panel() {
    let mut harness = Harness::new();
    for open_after in [true, false] {
        open(&mut harness);
        typed(&mut harness, "show or hide the agent");
        named(&mut harness, Named::Enter);

        assert_eq!(harness.app.agent_open(), open_after);
        assert!(harness.app.tool().is_none());
    }
}

#[test]
fn a_connected_host_is_offered_disconnect_but_not_connect() {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![profile("alpha")]));
    connect(&mut harness, 1, "alpha", false);
    harness.sent();
    open(&mut harness);
    typed(&mut harness, "@alpha");

    named(&mut harness, Named::Enter);

    assert_eq!(harness.sent(), [Command::Disconnect { session: 1 }]);
}

#[test]
fn a_connection_that_comes_up_while_the_palette_is_open_is_no_longer_offered() {
    let mut harness = Harness::new();
    harness.feed(Event::Profiles(vec![profile("alpha")]));
    open(&mut harness);
    typed(&mut harness, "@");

    connect(&mut harness, 1, "alpha", false);
    assert_eq!(labels(&harness), ["Disconnect alpha"]);

    harness.feed(Event::SessionHealth { session: 1, healthy: false });
    assert!(labels(&harness).contains(&"Connect alpha".to_string()));

    harness.feed(Event::Disconnected { session: 1, name: "alpha".to_string() });
    assert_eq!(labels(&harness), ["Connect alpha"]);
}

#[test]
fn outside_files_the_palette_offers_no_file_command_and_a_file_result_goes_to_files() {
    let mut harness = Harness::new();
    let start = harness.start_folder();
    list_local(&mut harness, vec![file(&start, "notes.txt")]);
    harness.app.set_workspace(crate::workspace::Workspace::Logs);

    open(&mut harness);
    let offered = labels(&harness);
    assert!(!offered.contains(&Action::Refresh.title()), "{offered:?}");
    assert!(offered.contains(&Action::Search.title()), "{offered:?}");

    typed(&mut harness, "#notes");
    named(&mut harness, Named::Enter);
    assert_eq!(harness.app.workspace(), crate::workspace::Workspace::Files);
}

#[test]
fn a_settings_command_opens_settings_on_that_category() {
    let mut harness = Harness::new();
    open(&mut harness);
    typed(&mut harness, ">settings: appearance");

    named(&mut harness, Named::Enter);

    assert!(harness.app.tool().is_none());
    let state = harness.app.settings_state().expect("settings are open");
    assert_eq!(state.category, crate::settings_view::SettingsCategory::Appearance);
}

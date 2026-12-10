use iced::Size;

use crate::geometry::ROW_HEIGHT;
use crate::testing::Harness;

use super::*;
use crate::bookmarks::BookmarksState;
use crate::tools::Tool;

#[test]
fn the_overlay_is_absent_when_no_tool_is_open() {
    let harness = Harness::new();

    assert!(overlay(&harness.app).is_none());
}

#[test]
fn the_bookmark_dialog_has_its_own_size() {
    let window = Size::new(1100.0, 700.0);

    assert_eq!(
        frame_size(&Tool::Bookmarks(BookmarksState::new(Vec::new())), window),
        Size::new(BOOKMARKS_WIDTH, BOOKMARKS_HEIGHT)
    );
}

#[test]
fn the_list_area_of_each_tool_never_shrinks_below_one_row() {
    let tiny = Size::new(10.0, 10.0);

    assert_eq!(list_height(&Tool::Bookmarks(BookmarksState::new(Vec::new())), tiny), ROW_HEIGHT);
    assert_eq!(
        list_height(&Tool::Bookmarks(BookmarksState::new(Vec::new())), Size::new(1100.0, 700.0)),
        BOOKMARKS_HEIGHT - BOOKMARKS_CHROME
    );
}

#[test]
fn the_empty_hint_points_at_the_add_action() {
    assert_eq!(
        bookmarks_hint(0),
        Some("No bookmarks yet. Press the bookmark button in the toolbar to save the folder you are in.".to_string())
    );
    assert_eq!(bookmarks_hint(2), None);
}

#[test]
fn the_bookmark_place_column_gets_fewer_cells_in_a_narrower_window() {
    let wide = bookmark_place_cells(Size::new(1100.0, 700.0));
    let narrow = bookmark_place_cells(Size::new(480.0, 320.0));

    assert!(wide > narrow);
    assert!(narrow >= 1);
}

#[test]
fn a_long_bookmark_path_is_shortened_with_an_ellipsis_to_the_column() {
    let long = "/home/tester/projects/a/very/deep/folder/structure/that/does/not/fit/in/the/column";

    let shown = fit_place(long, 20);

    assert!(shown.ends_with('\u{2026}'));
    assert!(unicode_width::UnicodeWidthStr::width(shown.as_str()) <= 20);
    assert_eq!(fit_place("/short", 20), "/short");
}

#[test]
fn the_palette_list_shows_only_whole_rows() {
    for height in [420.0, 441.0, 500.0, 700.0, 900.0] {
        let list = palette_list_height(Size::new(1280.0, height));

        assert_eq!(list % ROW_HEIGHT, 0.0, "{height} -> {list}");
        assert!(list >= ROW_HEIGHT);
    }
    assert_eq!(palette_list_height(Size::new(1280.0, 20.0)), ROW_HEIGHT);
}

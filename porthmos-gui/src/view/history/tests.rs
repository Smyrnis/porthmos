use super::*;
use crate::geometry::{DRAWER_HEADER_HEIGHT, ROW_HEIGHT, drawer_height};

#[test]
fn the_history_hint_depends_on_the_filter() {
    assert_eq!(history_hint(0, 0), Some("No transfers yet.".to_string()));
    assert_eq!(history_hint(0, 5), Some("No transfers match.".to_string()));
    assert_eq!(history_hint(3, 5), None);
}

#[test]
fn the_list_fills_the_bottom_panel_below_its_bars() {
    assert_eq!(
        list_height(drawer_height(800.0, None)),
        drawer_height(800.0, None) - DRAWER_HEADER_HEIGHT - BAR_HEIGHT - 2.0
    );
    assert_eq!(list_height(drawer_height(10.0, None)), ROW_HEIGHT);
}

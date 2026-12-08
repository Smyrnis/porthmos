use iced::{Point, Size};

use super::{
    CHROME_HEIGHT, COLUMN_HEADER_HEIGHT, DRAWER_HEADER_HEIGHT, DRAWER_MIN_HEIGHT, DRAWER_WINDOW_SHARE, Frame, HAIRLINE,
    Hit, LIST_TOP_INNER, PATH_BAR_HEIGHT, ROW_HEIGHT, STATUS_BAR_HEIGHT, STATUS_HEIGHT, SideWish, TAB_HEIGHT,
    drawer_contains, drawer_height, drawer_top, frame, hit_test, list_viewport, scroll_to_show, visible_range,
};
use crate::app::PanelSide;

#[test]
fn visible_range_covers_the_viewport_plus_overscan() {
    assert_eq!(visible_range(240.0, 240.0, 24.0, 1000, 3), 7..23);
}

#[test]
fn visible_range_at_the_top_starts_at_zero() {
    assert_eq!(visible_range(0.0, 240.0, 24.0, 1000, 3), 0..13);
    assert_eq!(visible_range(-50.0, 240.0, 24.0, 1000, 3), 0..13);
}

#[test]
fn visible_range_is_clamped_to_the_total() {
    assert_eq!(visible_range(1100.0, 240.0, 24.0, 50, 3), 42..50);
    assert_eq!(visible_range(99_999.0, 240.0, 24.0, 50, 3), 50..50);
}

#[test]
fn visible_range_of_an_empty_list_is_empty() {
    assert_eq!(visible_range(0.0, 240.0, 24.0, 0, 3), 0..0);
    assert_eq!(visible_range(500.0, 240.0, 24.0, 0, 3), 0..0);
}

#[test]
fn visible_range_survives_nonsense_geometry() {
    assert_eq!(visible_range(f32::NAN, 240.0, 24.0, 100, 2), 0..12);
    assert_eq!(visible_range(0.0, f32::NAN, 24.0, 100, 2), 0..2);
    assert_eq!(visible_range(0.0, 240.0, 0.0, 100, 2), 0..0);
}

#[test]
fn a_fifty_thousand_row_list_builds_only_the_visible_slice() {
    let range = visible_range(600_000.0, 700.0, 24.0, 50_000, 6);

    assert!(range.len() < 50, "{range:?}");
    assert_eq!(range.start, 24_994);
}

#[test]
fn a_row_already_in_view_keeps_the_offset() {
    assert_eq!(scroll_to_show(5, 0.0, 240.0, 24.0), 0.0);
    assert_eq!(scroll_to_show(9, 0.0, 240.0, 24.0), 0.0);
}

#[test]
fn a_row_below_the_view_scrolls_it_to_the_bottom_edge() {
    assert_eq!(scroll_to_show(10, 0.0, 240.0, 24.0), 24.0);
    assert_eq!(scroll_to_show(100, 0.0, 240.0, 24.0), 2184.0);
}

#[test]
fn a_row_above_the_view_scrolls_it_to_the_top_edge() {
    assert_eq!(scroll_to_show(2, 240.0, 240.0, 24.0), 48.0);
}

#[test]
fn a_view_smaller_than_a_row_still_lands_on_the_row() {
    assert_eq!(scroll_to_show(3, 0.0, 10.0, 24.0), 72.0);
    assert_eq!(scroll_to_show(3, 0.0, f32::NAN, 24.0), 72.0);
}

#[test]
fn the_list_viewport_is_the_window_minus_the_fixed_chrome() {
    assert_eq!(list_viewport(700.0), 700.0 - CHROME_HEIGHT);
    assert_eq!(list_viewport(50.0), ROW_HEIGHT);
}

fn wide() -> Frame {
    frame(Size::new(1280.0, 800.0), SideWish::Shown, true)
}

const LIST_TOP: f32 = 106.0;
const LEFT: f32 = 300.0;
const RIGHT: f32 = 700.0;

fn hit(x: f32, y: f32) -> Option<Hit> {
    hit_test(&wide(), Point::new(x, y), (0.0, 0.0), (100, 100), 0.0)
}

#[test]
fn the_chrome_is_the_sum_of_the_fixed_bars() {
    assert_eq!(ROW_HEIGHT, 24.0);
    assert_eq!(LIST_TOP_INNER, TAB_HEIGHT + 1.0 + PATH_BAR_HEIGHT + 1.0 + COLUMN_HEADER_HEIGHT + 1.0);
    assert_eq!(LIST_TOP_INNER, 97.0);
    assert_eq!(CHROME_HEIGHT, 8.0 + 2.0 + LIST_TOP_INNER + 1.0 + STATUS_HEIGHT + STATUS_BAR_HEIGHT);
    assert_eq!(CHROME_HEIGHT, 160.0);
    assert_eq!(wide().workspace.y + LIST_TOP_INNER, LIST_TOP);
}

#[test]
fn the_first_row_of_each_panel_is_hit() {
    assert_eq!(hit(286.0, 106.0), Some(Hit { side: PanelSide::Local, row: Some(0) }));
    assert_eq!(hit(590.0, 106.0), Some(Hit { side: PanelSide::Remote, row: Some(0) }));
}

#[test]
fn the_rail_side_agent_and_header_are_not_drop_targets() {
    for (x, y) in [(20.0, 200.0), (150.0, 200.0), (1000.0, 200.0), (300.0, 105.0), (f32::NAN, 200.0), (300.0, f32::NAN)]
    {
        assert_eq!(hit(x, y), None, "{x},{y}");
    }
}

#[test]
fn hit_test_finds_the_panel_and_row_under_the_pointer_with_scroll() {
    let row_three = LIST_TOP + ROW_HEIGHT * 3.0 + 5.0;

    assert_eq!(hit(LEFT, row_three), Some(Hit { side: PanelSide::Local, row: Some(3) }));
    assert_eq!(hit(RIGHT, row_three), Some(Hit { side: PanelSide::Remote, row: Some(3) }));
    let scrolled = hit_test(&wide(), Point::new(LEFT, row_three), (48.0, 0.0), (100, 100), 0.0);
    assert_eq!(scrolled, Some(Hit { side: PanelSide::Local, row: Some(5) }));
    let remote_scrolled = hit_test(&wide(), Point::new(RIGHT, row_three), (48.0, 96.0), (100, 100), 0.0);
    assert_eq!(remote_scrolled, Some(Hit { side: PanelSide::Remote, row: Some(7) }));
}

#[test]
fn the_divider_between_the_panels_hits_nothing() {
    let workspace = wide().workspace;
    let divider = workspace.x + (workspace.width - HAIRLINE) / 2.0;

    assert!(hit(divider - 0.5, 200.0).is_some());
    assert_eq!(hit(divider + 0.5, 200.0), None);
    assert!(hit(divider + 1.5, 200.0).is_some());
    assert_eq!(hit(workspace.x + workspace.width, 200.0), None);
}

#[test]
fn the_footer_and_the_status_bar_are_not_drop_targets() {
    let list_bottom = LIST_TOP + 800.0 - CHROME_HEIGHT;

    assert!(hit(LEFT, list_bottom - 1.0).is_some());
    assert_eq!(hit(LEFT, list_bottom + 3.0), None);
    assert_eq!(hit(LEFT, 790.0), None);
}

#[test]
fn hit_test_past_the_last_row_hits_the_panel_only() {
    let point = Point::new(LEFT, LIST_TOP + ROW_HEIGHT * 5.0 + 1.0);

    let hit = hit_test(&wide(), point, (0.0, 0.0), (5, 5), 0.0);

    assert_eq!(hit, Some(Hit { side: PanelSide::Local, row: None }));
}

#[test]
fn an_open_bottom_panel_takes_the_bottom_of_the_list() {
    let near_bottom = Point::new(LEFT, LIST_TOP + 800.0 - CHROME_HEIGHT - 10.0);

    assert_eq!(hit_test(&wide(), near_bottom, (0.0, 0.0), (100, 100), 281.0), None);
    assert!(hit_test(&wide(), near_bottom, (0.0, 0.0), (100, 100), 0.0).is_some());
}

#[test]
fn the_drawer_takes_a_share_of_the_window_but_never_less_than_its_minimum() {
    assert_eq!(drawer_height(1000.0), 1000.0 * DRAWER_WINDOW_SHARE);
    assert_eq!(drawer_height(400.0), DRAWER_MIN_HEIGHT);
    assert_eq!(drawer_height(f32::NAN), DRAWER_MIN_HEIGHT);
}

#[test]
fn the_drawer_always_leaves_room_for_the_chrome_and_one_file_row() {
    for window in [320.0_f32, 360.0, 420.0, 480.0, 700.0, 1200.0] {
        let height = drawer_height(window);
        assert!(CHROME_HEIGHT + height + HAIRLINE + ROW_HEIGHT <= window, "{window}: {height}");
        assert!(height > DRAWER_HEADER_HEIGHT, "{window}: {height}");
    }
}

#[test]
fn the_bottom_panel_starts_where_it_is_drawn() {
    assert_eq!(drawer_top(&wide(), 800.0), 493.0);
    assert!(drawer_contains(&wide(), 800.0, Point::new(LEFT, 493.0)));
    assert!(drawer_contains(&wide(), 800.0, Point::new(LEFT, 772.5)));
    assert!(!drawer_contains(&wide(), 800.0, Point::new(LEFT, 492.5)));
    assert!(!drawer_contains(&wide(), 800.0, Point::new(LEFT, 773.0)));
}

#[test]
fn the_drawer_region_rejects_points_beside_it_and_nonsense() {
    for (x, y) in [(150.0, 500.0), (1000.0, 500.0), (f32::NAN, 500.0), (-1.0, 500.0)] {
        assert!(!drawer_contains(&wide(), 800.0, Point::new(x, y)), "{x},{y}");
    }
}

mod frames {
    use iced::{Rectangle, Size};

    use crate::geometry::{SideWish, agent_needs, frame};

    #[test]
    fn a_wide_window_has_side_and_agent() {
        let f = frame(Size::new(1280.0, 800.0), SideWish::Shown, true);
        assert_eq!((f.side, f.agent), (236.0, 372.0));
        assert_eq!(f.workspace, Rectangle { x: 285.0, y: 9.0, width: 606.0, height: 764.0 });
    }

    #[test]
    fn the_agent_goes_before_the_side_panel() {
        let f = frame(Size::new(1000.0, 700.0), SideWish::Shown, true);
        assert_eq!((f.side, f.agent, f.workspace.width), (236.0, 0.0, 706.0));
    }

    #[test]
    fn a_narrow_window_hides_the_side_panel_unless_the_view_needs_it() {
        assert_eq!(frame(Size::new(700.0, 500.0), SideWish::Shown, false).side, 0.0);
        assert_eq!(frame(Size::new(700.0, 500.0), SideWish::Required, false).side, 236.0);
        assert_eq!(frame(Size::new(1280.0, 800.0), SideWish::Hidden, false).side, 0.0);
    }

    #[test]
    fn nonsense_sizes_never_go_negative() {
        for size in [Size::new(0.0, 0.0), Size::new(f32::NAN, 600.0), Size::new(100.0, f32::INFINITY)] {
            let f = frame(size, SideWish::Required, true);
            assert!(f.workspace.width >= 0.0 && f.workspace.height >= 0.0 && f.agent >= 0.0, "{size:?}");
        }
    }

    #[test]
    fn the_agent_needs_this_much() {
        assert_eq!((agent_needs(236.0), agent_needs(0.0)), (1040.0, 804.0));
        assert_eq!(frame(Size::new(1040.0, 700.0), SideWish::Shown, true).agent, 300.0);
        assert_eq!(frame(Size::new(1039.0, 700.0), SideWish::Shown, true).agent, 0.0);
    }
}

#[test]
fn a_wide_window_gives_the_rail_room_for_labels() {
    use crate::geometry::{HAIRLINE, RAIL_LABELED_WIDTH, RAIL_LABELS_FROM, RAIL_WIDTH, SIDE_WIDTH, SideWish};
    use crate::geometry::{agent_needs, frame, rail_width};

    let narrow = Size::new(RAIL_LABELS_FROM - 1.0, 800.0);
    let wide = Size::new(RAIL_LABELS_FROM, 800.0);

    assert_eq!((rail_width(narrow.width), rail_width(wide.width)), (RAIL_WIDTH, RAIL_LABELED_WIDTH));
    assert_eq!(frame(wide, SideWish::Hidden, false).workspace.x, RAIL_LABELED_WIDTH + HAIRLINE);
    assert!(agent_needs(SIDE_WIDTH) - RAIL_WIDTH + RAIL_LABELED_WIDTH <= RAIL_LABELS_FROM);
}

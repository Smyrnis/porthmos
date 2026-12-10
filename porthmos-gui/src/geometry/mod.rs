use std::ops::Range;

use iced::{Point, Rectangle, Size};

use crate::app::PanelSide;

pub const ROW_HEIGHT: f32 = porthmos_ui::size::ROW;
pub const TOOLBAR_HEIGHT: f32 = 44.0;
pub const PANE_HEADER_HEIGHT: f32 = 34.0;
pub const COLUMN_HEADER_HEIGHT: f32 = porthmos_ui::size::COLUMN_HEADER;
pub const STATUS_HEIGHT: f32 = 26.0;
pub const HAIRLINE: f32 = 1.0;
pub const DRAWER_HEADER_HEIGHT: f32 = 28.0;
pub const DRAWER_MIN_HEIGHT: f32 = 144.0;
pub const DRAWER_WINDOW_SHARE: f32 = 0.35;
pub const LIST_TOP_INNER: f32 =
    TOOLBAR_HEIGHT + HAIRLINE + PANE_HEADER_HEIGHT + HAIRLINE + COLUMN_HEADER_HEIGHT + HAIRLINE;

pub const RAIL_WIDTH: f32 = 48.0;
pub const SIDE_WIDTH: f32 = 208.0;
pub const GAP: f32 = 8.0;
pub const WORKSPACE_MIN_WIDTH: f32 = 440.0;
pub const PANEL_AGENT_WIDTH: f32 = 372.0;
pub const PANEL_AGENT_MIN_WIDTH: f32 = 300.0;
pub const DRAWER_HANDLE: f32 = 5.0;
pub const STATUS_BAR_HEIGHT: f32 = 26.0;
pub const CHROME_HEIGHT: f32 = GAP + 2.0 * HAIRLINE + LIST_TOP_INNER + HAIRLINE + STATUS_HEIGHT + STATUS_BAR_HEIGHT;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub side: f32,
    pub workspace: Rectangle,
    pub agent: f32,
}

pub fn agent_needs(side: f32) -> f32 {
    RAIL_WIDTH + side + WORKSPACE_MIN_WIDTH + 2.0 * GAP + PANEL_AGENT_MIN_WIDTH
}

pub fn frame(window: Size, side: bool, agent: bool, wanted: Option<f32>) -> Frame {
    if !window.width.is_finite() || !window.height.is_finite() {
        return Frame { side: 0.0, workspace: Rectangle::with_size(Size::ZERO), agent: 0.0 };
    }
    let side = if side { SIDE_WIDTH } else { 0.0 };
    let room = window.width - RAIL_WIDTH - side - WORKSPACE_MIN_WIDTH - 2.0 * GAP;
    let agent = if agent && room >= PANEL_AGENT_MIN_WIDTH {
        wanted.filter(|w| w.is_finite()).unwrap_or(PANEL_AGENT_WIDTH).max(PANEL_AGENT_MIN_WIDTH).min(room)
    } else {
        0.0
    };
    let beside = if agent > 0.0 { agent + GAP } else { 0.0 };
    let width = window.width - RAIL_WIDTH - side - GAP - beside - 2.0 * HAIRLINE;
    let height = window.height - GAP - STATUS_BAR_HEIGHT - 2.0 * HAIRLINE;
    let workspace = Rectangle {
        x: RAIL_WIDTH + side + HAIRLINE,
        y: GAP + HAIRLINE,
        width: width.max(0.0),
        height: height.max(0.0),
    };
    Frame { side, workspace, agent }
}

pub fn drawer_height(window_height: f32, wanted: Option<f32>) -> f32 {
    if !window_height.is_finite() {
        return DRAWER_MIN_HEIGHT;
    }
    let room = window_height - CHROME_HEIGHT - HAIRLINE - ROW_HEIGHT - DRAWER_HANDLE;
    let height = wanted.filter(|h| h.is_finite()).unwrap_or(window_height * DRAWER_WINDOW_SHARE);
    (height).max(DRAWER_MIN_HEIGHT).min(room).max(DRAWER_HEADER_HEIGHT + HAIRLINE)
}

pub fn drawer_top(frame: &Frame, drawer: f32) -> f32 {
    frame.workspace.y + frame.workspace.height - drawer
}

pub fn drawer_contains(frame: &Frame, drawer: f32, point: Point) -> bool {
    let left = frame.workspace.x;
    if !point.x.is_finite() || !point.y.is_finite() || point.x < left || point.x >= left + frame.workspace.width {
        return false;
    }
    let top = drawer_top(frame, drawer);
    point.y >= top && point.y < top + drawer
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub side: PanelSide,
    pub row: Option<usize>,
}

pub fn hit_test(
    frame: &Frame, point: Point, scrolls: (f32, f32), rows: (usize, usize), bottom: f32, only: Option<PanelSide>,
    row_height: f32,
) -> Option<Hit> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }
    let workspace = frame.workspace;
    let top = workspace.y + LIST_TOP_INNER;
    let footer = HAIRLINE + STATUS_HEIGHT;
    let list_height = (workspace.height - LIST_TOP_INNER - footer - bottom).max(ROW_HEIGHT);
    if point.y < top || point.y >= top + list_height {
        return None;
    }
    let panel_width = (workspace.width - HAIRLINE) / 2.0;
    let across = point.x - workspace.x;
    if !(0.0..workspace.width).contains(&across) {
        return None;
    }
    let side = match only {
        Some(side) => side,
        None if across < panel_width => PanelSide::Local,
        None if across >= panel_width + HAIRLINE => PanelSide::Remote,
        None => return None,
    };
    let (scroll, total) = match side {
        PanelSide::Local => (scrolls.0, rows.0),
        PanelSide::Remote => (scrolls.1, rows.1),
    };
    let row = ((point.y - top + scroll.max(0.0)) / row_height).floor() as usize;
    Some(Hit { side, row: (row < total).then_some(row) })
}

pub fn visible_range(offset: f32, viewport: f32, row_height: f32, total: usize, overscan: usize) -> Range<usize> {
    if row_height <= 0.0 || total == 0 {
        return 0..0;
    }
    let offset = offset.max(0.0);
    let viewport = viewport.max(0.0);
    let first = ((offset / row_height).floor() as usize).saturating_sub(overscan);
    let last = (((offset + viewport) / row_height).ceil() as usize).saturating_add(overscan);
    first.min(total)..last.min(total)
}

pub fn scroll_to_show(row: usize, offset: f32, viewport: f32, row_height: f32) -> f32 {
    let top = row as f32 * row_height;
    let bottom = top + row_height;
    let viewport = viewport.max(0.0);
    if top < offset {
        top
    } else if bottom > offset + viewport {
        (bottom - viewport).min(top)
    } else {
        offset
    }
}

pub fn list_viewport(window_height: f32) -> f32 {
    (window_height - CHROME_HEIGHT).max(ROW_HEIGHT)
}

#[cfg(test)]
mod tests;
pub const SERVER_HEADER_HEIGHT: f32 = 64.0;

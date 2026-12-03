use crate::bookmarks::BookmarksState;
use crate::palette::PaletteState;
use crate::preview_view::PreviewState;

#[derive(Debug)]
pub enum Tool {
    Bookmarks(BookmarksState),
    Preview(PreviewState),
    Palette(PaletteState),
    Sync,
}

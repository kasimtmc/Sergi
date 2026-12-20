//! The way between a grid's cell and the viewer: the picture grows out of its cell as it opens and goes back into it
//! as it closes. The grid on screen says where its cells are; the viewer moves its own page (`viewer.rs`).

use sergi_index::MediaItem;
use kompoz::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

/// How long the way takes.
pub const MILLIS: i32 = 280;

/// A grid on screen.
pub struct Cells {
    /// Where an item's cell is (in the window, px); none if it isn't laid out.
    pub place: Box<dyn Fn(i64) -> Option<Rect>>,
    /// Scrolls to the item unless its whole cell shows.
    pub reveal: Box<dyn Fn(i64)>,
}

thread_local! {
    /// The grids composed, the one on top last.
    static GRIDS: RefCell<Vec<(u64, Rc<Cells>)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// A grid came on screen; the number takes it away again.
pub fn add(cells: Cells) -> u64 {
    let n = NEXT.get();
    NEXT.set(n + 1);
    GRIDS.with_borrow_mut(|g| g.push((n, Rc::new(cells))));
    n
}

pub fn remove(number: u64) {
    GRIDS.with_borrow_mut(|g| g.retain(|(n, _)| *n != number));
}

fn top() -> Option<Rc<Cells>> {
    GRIDS.with_borrow(|g| g.last().map(|(_, c)| c.clone()))
}

/// Where the item's cell is in the grid on top.
pub fn place(id: i64) -> Option<Rect> {
    let cells = top()?;
    Snapshot::without_read_observation(|| (cells.place)(id))
}

pub fn reveal(id: i64) {
    if let Some(cells) = top() {
        Snapshot::without_read_observation(|| (cells.reveal)(id));
    }
}

fn away_state() -> &'static MutableState<Option<i64>> {
    static STATE: OnceLock<MutableState<Option<i64>>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(None))
}

/// The item whose picture is out of its cell, in the viewer (a state: the cell draws itself empty).
pub fn away() -> Option<i64> {
    away_state().get()
}

pub fn set_away(id: Option<i64>) {
    if away_state().peek() != id {
        away_state().set(id);
    }
}

/// The picture's width over its height, as it is shown: its thumbnail's (the library's size may be the file's, before
/// turning).
pub fn shape(item: &MediaItem) -> f32 {
    thumbnail_shape(item).unwrap_or(if item.width > 0 && item.height > 0 { item.width as f32 / item.height as f32 } else { 1.0 })
}

/// From the thumbnail made already.
fn thumbnail_shape(item: &MediaItem) -> Option<f32> {
    let (w, h) = if crate::safe::is_sealed(item) {
        let bytes = crate::safe::thumb(item)?;
        ::image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?
    } else {
        let file = [512, 256].into_iter().find_map(|s| crate::thumbs::cache().made(&sergi_index::thumb_key(item.id, item.modified_ms, s)))?;
        ::image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?
    };
    (w > 0 && h > 0).then(|| w as f32 / h as f32)
}

/// How big the viewer shows a picture of this shape: fitted in the window.
pub fn fitted(shape: f32, window: Size) -> Size {
    let width = window.width.min(window.height * shape);
    Size::new(width, width / shape)
}

fn between(from: f32, to: f32, at: f32) -> f32 {
    from + (to - from) * at
}

/// The viewer's page on its way: where its middle is, its scale, and what shows of it (around its middle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub middle: Offset,
    pub scale: f32,
    pub shown: Size,
}

/// The page `at` (0: in the cell, 1: in the viewer): `end` its pose in the viewer, `picture` the fitted picture.
pub fn pose(cell: Rect, picture: Size, end: Pose, at: f32) -> Pose {
    // (in the cell it is cropped, as the grid's thumbnails are)
    let cover = (cell.width() / picture.width).max(cell.height() / picture.height);
    Pose {
        middle: Offset::new(
            between((cell.left + cell.right) / 2.0, end.middle.x, at),
            between((cell.top + cell.bottom) / 2.0, end.middle.y, at),
        ),
        scale: between(cover, end.scale, at),
        shown: Size::new(between(cell.width(), end.shown.width, at), between(cell.height(), end.shown.height, at)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_starts_as_its_cell_and_ends_as_the_page() {
        let window = Size::new(1000.0, 2000.0);
        let picture = fitted(2.0, window);
        assert_eq!(picture, Size::new(1000.0, 500.0));
        assert_eq!(fitted(0.25, window), Size::new(500.0, 2000.0));
        let end = Pose { middle: Offset::new(500.0, 1000.0), scale: 1.0, shown: picture };
        let cell = Rect::new(250.0, 600.0, 500.0, 850.0);
        let start = pose(cell, picture, end, 0.0);
        assert_eq!(start, Pose { middle: Offset::new(375.0, 725.0), scale: 0.5, shown: Size::new(250.0, 250.0) });
        assert_eq!(pose(cell, picture, end, 1.0), end);
    }
}

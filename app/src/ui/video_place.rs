//! The video editor's placing of a channel put over the others: its picture's frame over the preview, dragged to
//! move it and from its lower right corner to size it. The place is kept as fractions of the whole picture; the
//! preview shows it there once the drag ends.

use crate::ui::editor::crop::fitted;
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerInputChange, PointerInputScope};
use sergi_edit::Rect01;
use sergi_edit::video::{Placement, VideoEdit};
use std::cell::Cell;
use std::rc::Rc;

/// How near the lower right corner a drag starts to size the picture (px).
const CORNER: f32 = 72.0;

#[derive(Clone, Copy)]
enum Held {
    Corner,
    All,
}

/// What a drag from `at` holds of the picture at `r` (where [`fitted`] put the whole): its corner, itself, or nothing.
fn grab(at: Offset, r: Rect01, (x0, y0, dw, dh): (f32, f32, f32, f32)) -> Option<Held> {
    let (l, t, right, b) = (x0 + r.x * dw, y0 + r.y * dh, x0 + (r.x + r.w) * dw, y0 + (r.y + r.h) * dh);
    if ((at.x - right).powi(2) + (at.y - b).powi(2)).sqrt() < CORNER {
        Some(Held::Corner)
    } else if (l..=right).contains(&at.x) && (t..=b).contains(&at.y) {
        Some(Held::All)
    } else {
        None
    }
}

/// The frame of `channel`'s picture over the preview of a `w` × `h` picture (as it comes out), fitted in the space
/// the preview has.
#[kompozable]
pub fn PlaceFrame(edit: VideoEdit, channel: usize, w: f32, h: f32, modifier: Modifier, change: Rc<dyn Fn(VideoEdit)>) {
    let Some(placed) = edit.channels.get(channel).map(|c| c.placement) else { return };
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    // (while a drag goes on: the frame as it is, the edit changed once at its end)
    let live = remember_keyed(channel, || mutable_state_of(None::<Placement>));
    let now = live.get().unwrap_or(placed);
    let (sz, lv) = (size.clone(), live.clone());
    let drag = move |s: PointerInputScope| {
        let (sz1, sz2, l1, l2, l3, l4, e) = (sz.clone(), sz.clone(), lv.clone(), lv.clone(), lv.clone(), lv.clone(), edit.clone());
        let held = Rc::new(Cell::new(None::<Held>));
        let (h1, h2, change) = (held.clone(), held.clone(), change.clone());
        async move {
            s.detect_drag_gestures(move |c: &PointerInputChange, delta: Offset| {
                let Some(held) = h1.get() else { return };
                c.consume();
                let (bw, bh) = sz1.get();
                let (_, _, dw, dh) = fitted(w, h, bw, bh, 0.0);
                let p = l1.get().unwrap_or(placed);
                let (dx, dy) = (delta.x / dw, delta.y / dh);
                l1.set(Some(match held {
                    Held::Corner => p.sized(dx, dy),
                    Held::All => p.moved(dx, dy),
                }));
            })
            .on_drag_start(move |at: Offset| {
                let (bw, bh) = sz2.get();
                h2.set(grab(at, l2.get().unwrap_or(placed).rect, fitted(w, h, bw, bh, 0.0)));
            })
            .on_drag_end(move || {
                if let Some(p) = l3.get() {
                    let mut n = e.clone();
                    n.channels[channel].placement = p;
                    l3.set(None);
                    change(n);
                }
            })
            .on_drag_cancel(move || l4.set(None))
            .await
        }
    };
    let resized = size.clone();
    Canvas(
        modifier = modifier
            .fill_max_size()
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((w as i32, h as i32, channel, placed.rect.x.to_bits(), placed.rect.y.to_bits(), placed.rect.w.to_bits()), drag),
        on_draw = move |scope: &mut DrawScope| {
            let (x0, y0, dw, dh) = fitted(w, h, scope.size().width, scope.size().height, 0.0);
            let r = now.rect;
            let (l, t, right, b) = (x0 + r.x * dw, y0 + r.y * dh, x0 + (r.x + r.w) * dw, y0 + (r.y + r.h) * dh);
            let line = 2.0;
            for (x, y, ww, hh) in [(l, t, right - l, line), (l, b - line, right - l, line), (l, t, line, b - t), (right - line, t, line, b - t)] {
                kompoz::named_args!(scope.draw_rect(crate::ui::editor::tiles::ACCENT, top_left = Offset::new(x, y), size = Size::new(ww, hh)));
            }
            // the corner it is sized from
            let k = 18.0;
            kompoz::named_args!(scope.draw_rect(
                crate::ui::editor::tiles::ACCENT,
                top_left = Offset::new(right - k, b - k),
                size = Size::new(k, k)
            ));
        },
    );
}

//! The video editor's crop: a frame over the preview (its corners dragged, moved from inside) and the photo editor's
//! ratios. The crop is kept as fractions of the picture as shown (turned); the preview shows it cropped once the tool
//! is left.

use crate::ui::editor::crop::{Held, Ratio, RatioChips, draw_frame, fitted, grab};
use sergi_edit::video::VideoEdit;
use sergi_edit::{Rect01, centered_crop, move_corner, move_crop};
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerInputChange, PointerInputScope};
use std::cell::Cell;
use std::rc::Rc;

const WHOLE: Rect01 = Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

/// The ratio chosen, and the width / height it keeps (none: free).
pub type Kept = (Ratio, Option<f32>);

/// The picture's size as shown: the player's (`size`, before any turn) turned by the file's own `rotation` (degrees)
/// and the edit's quarter turns.
pub fn shown_size(size: (u32, u32), rotation: u32, edit: &VideoEdit) -> (f32, f32) {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    if (rotation as i32 / 90 + edit.look().quarter_turns).rem_euclid(2) == 1 { (h, w) } else { (w, h) }
}

/// The frame over the preview of a `w` × `h` picture (as shown), fitted in the space the preview has.
#[kompozable]
pub fn CropFrame(edit: VideoEdit, kept: MutableState<Kept>, w: f32, h: f32, modifier: Modifier, change: Rc<dyn Fn(VideoEdit)>) {
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    // (while a drag goes on: the frame as it is, the edit changed once at its end)
    let live = remember(|| mutable_state_of(None::<Rect01>));
    let crop = live.get().or(edit.look().crop).unwrap_or(WHOLE);
    let (sz, lv, kp, e) = (size.clone(), live.clone(), kept.clone(), edit.clone());
    let drag = move |s: PointerInputScope| {
        let (sz1, sz2, l1, l2, l3, kp, e1, e2) = (sz.clone(), sz.clone(), lv.clone(), lv.clone(), lv.clone(), kp.clone(), e.clone(), e.clone());
        let held = Rc::new(Cell::new(None::<Held>));
        let (h1, h2, change) = (held.clone(), held.clone(), change.clone());
        async move {
            s.detect_drag_gestures(move |c: &PointerInputChange, delta: Offset| {
                c.consume();
                let Some(held) = h1.get() else { return };
                let (bw, bh) = sz1.get();
                let (_, _, dw, dh) = fitted(w, h, bw, bh, 0.0);
                let r = l1.get().or(e1.look().crop).unwrap_or(WHOLE);
                let (dx, dy) = (delta.x / dw, delta.y / dh);
                l1.set(Some(match held {
                    Held::Corner(corner) => move_corner(r, corner, dx, dy, kp.get().1, w, h),
                    Held::All => move_crop(r, dx, dy),
                }));
            })
            .on_drag_start(move |at: Offset| {
                let (bw, bh) = sz2.get();
                h2.set(grab(at, l2.get().or(e2.look().crop).unwrap_or(WHOLE), fitted(w, h, bw, bh, 0.0)));
            })
            .on_drag_end(move || {
                if let Some(r) = l3.get() {
                    let mut n = e2.clone();
                    let kept = Some(r).filter(|r| *r != WHOLE);
                    n.set_frame(|l| l.crop = kept);
                    l3.set(None);
                    change(n);
                }
            })
            .await
        }
    };
    let resized = size.clone();
    Canvas(
        modifier = modifier
            .fill_max_size()
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((w as i32, h as i32), drag),
        on_draw = move |scope: &mut DrawScope| {
            let (bw, bh) = (scope.size().width, scope.size().height);
            draw_frame(scope, crop, fitted(w, h, bw, bh, 0.0));
        },
    );
}

/// The ratios: one picked crops the middle of the picture to it (the picture's own: the whole of it).
#[kompozable]
pub fn CropRatios(edit: VideoEdit, kept: MutableState<Kept>, w: f32, h: f32, change: Rc<dyn Fn(VideoEdit)>) {
    let selected = kept.get().0;
    RatioChips(
        selected,
        w,
        h,
        Rc::new(move |r: Ratio, k: Option<f32>| {
            kept.set((r, k));
            let mut n = edit.clone();
            let crop = match r {
                Ratio::Free => n.look().crop,
                Ratio::Original => None,
                _ => k.map(|k| centered_crop(k, w, h)),
            };
            n.set_frame(|l| l.crop = crop);
            change(n);
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_size_counts_every_turn() {
        let mut e = VideoEdit::new(1_000.0);
        assert_eq!(shown_size((1920, 1080), 0, &e), (1920.0, 1080.0));
        // a phone's portrait video, stored on its side
        assert_eq!(shown_size((1920, 1080), 90, &e), (1080.0, 1920.0));
        e.set_look(|l| l.quarter_turns = 1);
        assert_eq!(shown_size((1920, 1080), 90, &e), (1920.0, 1080.0));
        assert_eq!(shown_size((1920, 1080), 0, &e), (1080.0, 1920.0));
    }
}

//! The Crop tab: the frame over the whole picture with its four corner handles, the ratios, turn, flips, straighten,
//! perspective, bend, the picture's own corners pulled freely.

use crate::Res;
use sergi_edit::{Corner, EditStack, History, Rect01, centered_crop, move_corner, move_crop, warp};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerInputChange, PointerInputScope};
use std::rc::Rc;

/// The ratios offered: none (free), the picture's own, the screen's (upright or lying), and fixed ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ratio {
    Free,
    Original,
    Screen { tall: bool },
    Fixed(f32, &'static str),
    Cinema,
}

const RATIOS: [Ratio; 14] = [
    Ratio::Free,
    Ratio::Original,
    Ratio::Screen { tall: true },
    Ratio::Screen { tall: false },
    Ratio::Fixed(1.0, "1:1"),
    Ratio::Fixed(3.0 / 4.0, "3:4"),
    Ratio::Fixed(4.0 / 3.0, "4:3"),
    Ratio::Fixed(16.0 / 9.0, "16:9"),
    Ratio::Fixed(9.0 / 16.0, "9:16"),
    Ratio::Fixed(2.0 / 3.0, "2:3"),
    Ratio::Fixed(3.0 / 2.0, "3:2"),
    Ratio::Fixed(18.0 / 9.0, "18:9"),
    Ratio::Fixed(9.0 / 18.0, "9:18"),
    Ratio::Cinema,
];

/// The tab's tools that have something to set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropTool {
    Ratio,
    Straighten,
    Horizontal,
    Vertical,
    Bend,
    /// The corners pulled one by one.
    Free,
}

impl CropTool {
    /// All but the ratio (the turns and flips lie between it and them).
    const BENDING: [CropTool; 5] = [CropTool::Straighten, CropTool::Horizontal, CropTool::Vertical, CropTool::Bend, CropTool::Free];

    fn label(self) -> StringResource {
        match self {
            CropTool::Ratio => Res::string::crop_ratio(),
            CropTool::Straighten => Res::string::straighten(),
            CropTool::Horizontal => Res::string::crop_horizontal(),
            CropTool::Vertical => Res::string::crop_vertical(),
            CropTool::Bend => Res::string::crop_bend(),
            CropTool::Free => Res::string::crop_free(),
        }
    }

    fn icon(self) -> ImageVector {
        match self {
            CropTool::Ratio => crate::ui::icons::AspectRatio(),
            CropTool::Straighten => crate::ui::icons::Straighten(),
            CropTool::Horizontal => crate::ui::icons::PanoramaVertical(),
            CropTool::Vertical => crate::ui::icons::PanoramaHorizontal(),
            CropTool::Bend => crate::ui::icons::PanoramaPhotosphere(),
            CropTool::Free => crate::ui::icons::Transform(),
        }
    }

    /// Its slider's value, and what is either side of 0.
    fn value(self, s: &EditStack) -> Option<(f32, f32)> {
        match self {
            CropTool::Straighten => Some((s.straighten, 45.0)),
            CropTool::Horizontal => Some((s.tilt.0, 1.0)),
            CropTool::Vertical => Some((s.tilt.1, 1.0)),
            CropTool::Bend => Some((s.bend, 1.0)),
            CropTool::Ratio | CropTool::Free => None,
        }
    }

    fn set(self, s: &mut EditStack, v: f32) {
        // (half degrees, hundredths; 0 easy to come back to)
        let fine = if v.abs() < 0.02 { 0.0 } else { (v * 100.0).round() / 100.0 };
        match self {
            CropTool::Straighten => s.straighten = (v * 2.0).round() / 2.0,
            CropTool::Horizontal => s.tilt.0 = fine,
            CropTool::Vertical => s.tilt.1 = fine,
            CropTool::Bend => s.bend = fine,
            CropTool::Ratio | CropTool::Free => {}
        }
    }

    fn used(self, s: &EditStack) -> bool {
        match self {
            CropTool::Ratio => s.crop.is_some(),
            CropTool::Free => s.free != [(0.0, 0.0); 4],
            _ => self.value(s).is_some_and(|(v, _)| v != 0.0),
        }
    }
}

/// The tab's own state: the chosen tool, and the ratio the frame keeps (width / height).
#[derive(Clone)]
pub struct CropUi {
    pub tool: MutableState<CropTool>,
    ratio: MutableState<Ratio>,
    kept: MutableState<Option<f32>>,
}

#[kompozable]
pub fn remember_crop_ui() -> CropUi {
    CropUi {
        tool: remember(|| mutable_state_of(CropTool::Ratio)),
        ratio: remember(|| mutable_state_of(Ratio::Free)),
        kept: remember(|| mutable_state_of(None)),
    }
}

impl CropUi {
    fn free_ratio(&self) {
        self.ratio.set(Ratio::Free);
        self.kept.set(None);
    }
}

const WHOLE: Rect01 = Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

/// What a finger on the frame moves.
#[derive(Clone, Copy)]
pub(crate) enum Held {
    Corner(Corner),
    All,
}

fn edit(history: &MutableState<History>, f: impl FnOnce(&mut EditStack)) {
    let mut h = history.get();
    let mut s = h.current().clone();
    f(&mut s);
    h.push(s);
    history.set(h);
}

/// Where the picture (`w` × `h` pixels) sits, fitted in a box of `bw` × `bh` with 16 dp (`pad` px) around it.
pub(crate) fn fitted(w: f32, h: f32, bw: f32, bh: f32, pad: f32) -> (f32, f32, f32, f32) {
    let (aw, ah) = ((bw - 2.0 * pad).max(1.0), (bh - 2.0 * pad).max(1.0));
    let s = (aw / w).min(ah / h);
    let (dw, dh) = (w * s, h * s);
    ((bw - dw) / 2.0, (bh - dh) / 2.0, dw, dh)
}

/// The crop's frame over the preview (whose picture is `w` × `h`): darker outside, corners to drag, moved from inside.
#[kompozable]
pub fn CropFrame(history: MutableState<History>, ui: CropUi, w: u32, h: u32) {
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    let pad = LocalDensity.current().to_px(16.dp());
    let crop = history.get().shown().crop.unwrap_or(WHOLE);
    let (w, h) = (w as f32, h as f32);
    let (sz, hist, kept) = (size.clone(), history.clone(), ui.kept.clone());
    let drag = move |s: PointerInputScope| {
        let (sz1, sz2, h1, h2, h3) = (sz.clone(), sz.clone(), hist.clone(), hist.clone(), hist.clone());
        let held = std::rc::Rc::new(std::cell::Cell::new(None::<Held>));
        let (c1, c2, kept) = (held.clone(), held.clone(), kept.clone());
        async move {
            s.detect_drag_gestures(move |change: &PointerInputChange, delta: Offset| {
                change.consume();
                let Some(held) = c1.get() else { return };
                let (bw, bh) = sz1.get();
                let (_, _, dw, dh) = fitted(w, h, bw, bh, pad);
                let mut hs = h1.get();
                let mut st = hs.shown().clone();
                let r = st.crop.unwrap_or(WHOLE);
                let (dx, dy) = (delta.x / dw, delta.y / dh);
                st.crop = Some(match held {
                    Held::Corner(c) => move_corner(r, c, dx, dy, kept.get(), w, h),
                    Held::All => move_crop(r, dx, dy),
                })
                .filter(|r| *r != WHOLE);
                hs.set_live(st);
                h1.set(hs);
            })
            .on_drag_start(move |at: Offset| {
                let (bw, bh) = sz2.get();
                c2.set(grab(at, h2.get().shown().crop.unwrap_or(WHOLE), fitted(w, h, bw, bh, pad)));
            })
            .on_drag_end(move || {
                let mut hs = h3.get();
                hs.commit_live();
                h3.set(hs);
            })
            .await
        }
    };
    let resized = size.clone();
    Canvas(
        modifier = Modifier
            .fill_max_size()
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((w as i32, h as i32), drag),
        on_draw = move |scope: &mut DrawScope| {
            let (bw, bh) = (scope.size().width, scope.size().height);
            draw_frame(scope, crop, fitted(w, h, bw, bh, pad));
        },
    );
}

/// What a drag starting `at` holds: the corner nearest the finger, else the frame itself from inside it. `picture`:
/// where the picture sits ([`fitted`]).
pub(crate) fn grab(at: Offset, r: Rect01, (x0, y0, dw, dh): (f32, f32, f32, f32)) -> Option<Held> {
    let (l, t, rr, b) = (x0 + r.x * dw, y0 + r.y * dh, x0 + (r.x + r.w) * dw, y0 + (r.y + r.h) * dh);
    let corners = [(Corner::TopLeft, l, t), (Corner::TopRight, rr, t), (Corner::BottomLeft, l, b), (Corner::BottomRight, rr, b)];
    let near = corners
        .iter()
        .map(|(c, x, y)| (*c, ((at.x - x).powi(2) + (at.y - y).powi(2)).sqrt()))
        .filter(|(_, d)| *d < 96.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let inside = (l..=rr).contains(&at.x) && (t..=b).contains(&at.y);
    near.map(|(c, _)| Held::Corner(c)).or(inside.then_some(Held::All))
}

/// The crop's frame over the picture (where [`fitted`] put it): darker outside, white edges, the corners' handles.
pub(crate) fn draw_frame(scope: &mut DrawScope, crop: Rect01, (x0, y0, dw, dh): (f32, f32, f32, f32)) {
    let (l, t, r, b) = (x0 + crop.x * dw, y0 + crop.y * dh, x0 + (crop.x + crop.w) * dw, y0 + (crop.y + crop.h) * dh);
    let dim = kompoz::named_args!(Color::Black.copy(alpha = 0.55));
    for (x, y, ww, hh) in [(x0, y0, dw, t - y0), (x0, b, dw, y0 + dh - b), (x0, t, l - x0, b - t), (r, t, x0 + dw - r, b - t)] {
        kompoz::named_args!(scope.draw_rect(dim, top_left = Offset::new(x, y), size = Size::new(ww.max(0.0), hh.max(0.0))));
    }
    let line = 1.5;
    for (x, y, ww, hh) in [(l, t, r - l, line), (l, b - line, r - l, line), (l, t, line, b - t), (r - line, t, line, b - t)] {
        kompoz::named_args!(scope.draw_rect(Color::White, top_left = Offset::new(x, y), size = Size::new(ww, hh)));
    }
    // the corner handles: thick L's along the frame's corners
    let (k, th) = (28.0, 6.0);
    for (x, y, sx, sy) in [(l, t, 1.0, 1.0), (r, t, -1.0, 1.0), (l, b, 1.0, -1.0), (r, b, -1.0, -1.0)] {
        let hx = if sx > 0.0 { x } else { x - k };
        let hy = if sy > 0.0 { y } else { y - th };
        kompoz::named_args!(scope.draw_rect(Color::White, top_left = Offset::new(hx, hy), size = Size::new(k, th)));
        let vx = if sx > 0.0 { x } else { x - th };
        let vy = if sy > 0.0 { y } else { y - k };
        kompoz::named_args!(scope.draw_rect(Color::White, top_left = Offset::new(vx, vy), size = Size::new(th, k)));
    }
}

/// Over [`warp::whole`]'s picture (`w` × `h`, as the photo itself): the photo's corners and the middles of its edges to drag, what will be kept lighter.
#[kompozable]
pub fn FreeFrame(history: MutableState<History>, w: u32, h: u32) {
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    let pad = LocalDensity.current().to_px(16.dp());
    let dot = LocalDensity.current().to_px(7.dp());
    let (w, h) = (w as f32, h as f32);
    let (corners, kept) = warp::in_whole(history.get().shown(), w, h);
    let (sz, hist) = (size.clone(), history.clone());
    let drag = move |s: PointerInputScope| {
        let (sz1, sz2, h1, h2, h3) = (sz.clone(), sz.clone(), hist.clone(), hist.clone(), hist.clone());
        // the corners held: one, or an edge's two
        let held = std::rc::Rc::new(std::cell::RefCell::new(Vec::<usize>::new()));
        let (c1, c2) = (held.clone(), held.clone());
        async move {
            s.detect_drag_gestures(move |change: &PointerInputChange, delta: Offset| {
                change.consume();
                if c1.borrow().is_empty() {
                    return;
                }
                let (bw, bh) = sz1.get();
                let (_, _, dw, dh) = fitted(w, h, bw, bh, pad);
                let mut hs = h1.get();
                let st = warp::pull(hs.shown(), &c1.borrow(), delta.x / dw, delta.y / dh, w, h);
                hs.set_live(st);
                h1.set(hs);
            })
            .on_drag_start(move |at: Offset| {
                let (bw, bh) = sz2.get();
                let (x0, y0, dw, dh) = fitted(w, h, bw, bh, pad);
                let q = warp::in_whole(h2.get().shown(), w, h).0;
                *c2.borrow_mut() = handles(&q)
                    .into_iter()
                    .map(|(which, (x, y))| (which, (at.x - x0 - x * dw).hypot(at.y - y0 - y * dh)))
                    .filter(|(_, d)| *d < 96.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(which, _)| which)
                    .unwrap_or_default();
            })
            .on_drag_end(move || {
                let mut hs = h3.get();
                hs.commit_live();
                h3.set(hs);
            })
            .await
        }
    };
    let resized = size.clone();
    Canvas(
        modifier = Modifier
            .fill_max_size()
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((w as i32, h as i32), drag),
        on_draw = move |scope: &mut DrawScope| {
            let (x0, y0, dw, dh) = fitted(w, h, scope.size().width, scope.size().height, pad);
            let at = |p: (f32, f32)| Offset::new(x0 + p.0 * dw, y0 + p.1 * dh);
            let (a, b) = (at((kept.0, kept.1)), at((kept.2, kept.3)));
            let dim = Color::Black.copy(alpha = 0.6);
            for (x, y, ww, hh) in [(x0, y0, dw, a.y - y0), (x0, b.y, dw, y0 + dh - b.y), (x0, a.y, a.x - x0, b.y - a.y), (b.x, a.y, x0 + dw - b.x, b.y - a.y)] {
                kompoz::named_args!(scope.draw_rect(dim, top_left = Offset::new(x, y), size = Size::new(ww.max(0.0), hh.max(0.0))));
            }
            for i in 0..4 {
                kompoz::named_args!(scope.draw_line(Color::White.copy(alpha = 0.8), at(corners[i]), at(corners[(i + 1) % 4]), stroke_width = 2.0));
            }
            for (_, p) in handles(&corners) {
                kompoz::named_args!(scope.draw_circle(Color::White, radius = dot, center = at(p)));
            }
        },
    );
}

/// The four corners, then the middles of the four edges: what each moves, and where it is.
fn handles(q: &[(f32, f32); 4]) -> Vec<(Vec<usize>, (f32, f32))> {
    let edges = (0..4).map(|i| {
        let j = (i + 1) % 4;
        (vec![i, j], ((q[i].0 + q[j].0) / 2.0, (q[i].1 + q[j].1) / 2.0))
    });
    (0..4).map(|i| (vec![i], q[i])).chain(edges).collect()
}

#[kompozable]
pub fn CropTools(history: MutableState<History>, ui: CropUi, source: Option<(u32, u32)>) {
    let s = history.get().shown().clone();
    // the picture's shape after turning (what ratios are of)
    let shape = source.map(|size| turned(&s, size));
    let tool = ui.tool.get();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(6.dp()),
        content = move || {
            // the chosen tool's own settings, one line (always as high: the picture doesn't move)
            let (h, u, st) = (history.clone(), ui.clone(), s.clone());
            Box(
                modifier = Modifier.fill_max_width().height(48.dp()),
                content_alignment = Alignment::Center,
                content = move || match (tool, tool.value(&st)) {
                    (_, Some((value, end))) => ToolSlider(h.clone(), tool, value, end),
                    (CropTool::Free, _) => Text(string_resource(Res::string::crop_free_hint()), color = Color::White.copy(alpha = 0.75)),
                    // (none until the photo is read)
                    _ => {
                        if let Some((pw, ph)) = shape {
                            Ratios(h.clone(), u.clone(), pw, ph)
                        }
                    }
                },
            );
            let (history, ui, s) = (history.clone(), ui.clone(), s.clone());
            super::tiles::TileRow(std::rc::Rc::new(move |this: &mut LazyListScope| {
                let tile = |this: &mut LazyListScope, x: CropTool| {
                    let (chosen, used) = (ui.tool.clone(), x.used(&s));
                    this.item(content = move || {
                        let t = chosen.clone();
                        super::tiles::ToolTile(
                            x.icon(),
                            string_resource(x.label()),
                            Color::White,
                            std::rc::Rc::new(move || t.set(x)),
                            selected = chosen.get() == x,
                            marked = used,
                        );
                    });
                };
                tile(this, CropTool::Ratio);
                let (h, u) = (history.clone(), ui.clone());
                this.item(content = move || {
                    let (h, u) = (h.clone(), u.clone());
                    super::tiles::ToolTile(
                        crate::ui::icons::Rotate90DegreesCw(),
                        string_resource(Res::string::rotate()),
                        Color::White,
                        std::rc::Rc::new(move || {
                            u.free_ratio();
                            edit(&h, |st| st.turn())
                        }),
                    );
                });
                for down in [false, true] {
                    let h = history.clone();
                    this.item(content = move || {
                        let h = h.clone();
                        super::tiles::ToolTile(
                            crate::ui::icons::Flip(),
                            string_resource(if down { Res::string::flip_vertical() } else { Res::string::flip_horizontal() }),
                            Color::White,
                            std::rc::Rc::new(move || edit(&h, |st| if down { st.mirror_down() } else { st.mirror() })),
                            icon_turn = if down { 90.0 } else { 0.0 },
                        );
                    });
                }
                for x in CropTool::BENDING {
                    tile(this, x);
                }
                let (h, u) = (history.clone(), ui.clone());
                this.item(content = move || {
                    let (h, u) = (h.clone(), u.clone());
                    super::tiles::ToolTile(
                        crate::ui::icons::Restore(),
                        string_resource(Res::string::reset()),
                        Color::White,
                        std::rc::Rc::new(move || {
                            u.free_ratio();
                            edit(&h, |st| *st = st.flat())
                        }),
                    );
                });
            }));
        },
    );
}

/// A photo's size as `s` turns it.
fn turned(s: &EditStack, (w, h): (u32, u32)) -> (f32, f32) {
    if s.quarter_turns % 2 == 1 { (h as f32, w as f32) } else { (w as f32, h as f32) }
}

#[kompozable]
fn ToolSlider(history: MutableState<History>, tool: CropTool, value: f32, end: f32) {
    // (one line: the name, the slider with its value on its thumb)
    Row(
        modifier = Modifier.fill_max_width(),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(string_resource(tool.label()), color = Color::White, modifier = Modifier.width(88.dp()));
            let shown: crate::ui::slider::Label =
                if tool == CropTool::Straighten { Rc::new(|v: f32| format!("{v:+.1}°")) } else { Rc::new(|v: f32| format!("{:+.0}", v * 100.0)) };
            let (h1, h2) = (history.clone(), history.clone());
            ValueSlider(
                value,
                on_value_change = move |v| {
                    let mut h = h1.get();
                    let mut st = h.shown().clone();
                    tool.set(&mut st, v);
                    h.set_live(st);
                    h1.set(h);
                },
                value_range = -end..=end,
                on_value_change_finished = Some(std::rc::Rc::new(move || {
                    let mut h = h2.get();
                    h.commit_live();
                    h2.set(h);
                })),
                modifier = Modifier.weight(1.0),
                label = Some(shown),
            );
        },
    );
}

#[kompozable]
fn Ratios(history: MutableState<History>, ui: CropUi, pw: f32, ph: f32) {
    let u = ui.clone();
    RatioChips(
        ui.ratio.get(),
        pw,
        ph,
        Rc::new(move |r: Ratio, kept: Option<f32>| {
            u.ratio.set(r);
            u.kept.set(kept);
            edit(&history, |st| st.crop = kept.filter(|_| r != Ratio::Original).map(|k| centered_crop(k, pw, ph)))
        }),
    );
}

/// The ratios as chips, `selected` marked; `pick` is told the one tapped and the width / height it keeps (none: free)
/// for a `pw` × `ph` picture.
#[kompozable]
pub(crate) fn RatioChips(selected: Ratio, pw: f32, ph: f32, pick: Rc<dyn Fn(Ratio, Option<f32>)>) {
    let screen = LocalWindowInfo.current().container_size();
    let (short, long) = (screen.width.min(screen.height).max(1) as f32, screen.width.max(screen.height).max(1) as f32);
    LazyRow(
        modifier = Modifier.fill_max_width(),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        content = move |this: &mut LazyListScope| {
            for r in RATIOS {
                let pick = pick.clone();
                this.item(content = move || {
                    let text = match r {
                        Ratio::Free => string_resource(Res::string::ratio_free()),
                        Ratio::Original => string_resource(Res::string::ratio_original()),
                        Ratio::Screen { tall: true } => string_resource(Res::string::ratio_screen_tall()),
                        Ratio::Screen { tall: false } => string_resource(Res::string::ratio_screen_wide()),
                        Ratio::Cinema => string_resource(Res::string::ratio_cinema()),
                        Ratio::Fixed(_, t) => t.to_string(),
                    };
                    let kept = match r {
                        Ratio::Free => None,
                        Ratio::Original => Some(pw / ph),
                        Ratio::Screen { tall: true } => Some(short / long),
                        Ratio::Screen { tall: false } => Some(long / short),
                        Ratio::Cinema => Some(2.39),
                        Ratio::Fixed(k, _) => Some(k),
                    };
                    let pick = pick.clone();
                    FilterChip(
                        selected = selected == r,
                        on_click = move || pick(r, kept),
                        label = move || Text(text.clone()),
                    );
                });
            }
        },
    );
}

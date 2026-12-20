//! Drawing strokes with KompozR over a picture drawn at (`x`, `y`, `w`, `h`): a pen's line, a highlighter's
//! (darkening, see-through), neon (a glow under a bright core), and a mosaic or blur of the photo under them (the
//! photo made small and drawn back where the stroke goes).

use crate::watermark::draw::Scene;
use sergi_edit::markup::{Pen, Shape, Stroke as Mark};
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;

/// The way along a stroke's points, rounded between them (pixels).
fn free_path(pts: &[(f32, f32)]) -> Path {
    let mut p = Path::new();
    let Some(&(x0, y0)) = pts.first() else { return p };
    p.move_to(x0, y0);
    if pts.len() == 2 {
        p.line_to(pts[1].0, pts[1].1);
        return p;
    }
    // through the middles, the points pulling the line to them
    for w in pts.windows(2).skip(1) {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        p.quadratic_to(ax, ay, (ax + bx) / 2.0, (ay + by) / 2.0);
    }
    if let Some(&(x, y)) = pts.last() {
        p.line_to(x, y);
    }
    p
}

/// A stroke's path in pixels (the picture at `x`, `y`, `w` × `h`), a pen's line `lw` wide; and whether it is filled
/// rather than stroked.
fn path_of(st: &Mark, x: f32, y: f32, w: f32, h: f32, lw: f32) -> (Path, bool) {
    let pts: Vec<(f32, f32)> = st.points.iter().map(|&(px, py)| (x + px * w, y + py * h)).collect();
    let (a, b) = (pts[0], *pts.last().unwrap());
    let dot = |r: f32| {
        let mut p = Path::new();
        p.add_oval(Rect { left: a.0 - r, top: a.1 - r, right: a.0 + r, bottom: a.1 + r }, PathDirection::Clockwise);
        (p, true)
    };
    if pts.len() == 1 || (a.0 - b.0).hypot(a.1 - b.1) < 0.5 {
        return dot(lw / 2.0);
    }
    let rect = Rect { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) };
    match st.shape {
        Shape::Free => (free_path(&pts), false),
        Shape::Line => (free_path(&[a, b]), false),
        Shape::Arrow => {
            let mut p = free_path(&[a, b]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            let head = (lw * 4.0).max(12.0).min(len * 0.45);
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            for side in [-1.0f32, 1.0] {
                let t = angle + std::f32::consts::PI - side * 0.5;
                p.move_to(b.0, b.1);
                p.line_to(b.0 + head * t.cos(), b.1 + head * t.sin());
            }
            (p, false)
        }
        Shape::Rect => {
            let mut p = Path::new();
            p.add_rect(rect, PathDirection::Clockwise);
            (p, st.filled())
        }
        Shape::Ellipse => {
            let mut p = Path::new();
            p.add_oval(rect, PathDirection::Clockwise);
            (p, st.filled())
        }
    }
}

fn line(width: f32) -> DrawStyle {
    named_args!(Stroke(width = width, cap = StrokeCap::Round, join = StrokeJoin::Round)).into()
}

/// Draws plain pen lines alone, on a space `w` × `h` (a signature).
pub fn draw_lines(s: &mut DrawScope, lines: &[Mark], w: f32, h: f32) {
    for st in lines.iter().filter(|l| !l.points.is_empty()) {
        let lw = (st.width * w.min(h)).max(1.0);
        let (path, filled) = path_of(st, 0.0, 0.0, w, h, lw);
        named_args!(s.draw_path(&path, Color::from_argb(st.color), style = if filled { Fill } else { line(lw) }));
    }
}

/// Draws `strokes` over the picture (`scene`'s photo) at (`x`, `y`, `w`, `h`).
pub fn draw_strokes(scope: &mut DrawScope, scene: &Scene, strokes: &[Mark], x: f32, y: f32, w: f32, h: f32) {
    if strokes.is_empty() {
        return;
    }
    scope.clip_rect_with(x, y, x + w, y + h, kompoz::ui::graphics_context::ClipOp::Intersect, |s| {
        for st in strokes {
            if !st.points.is_empty() {
                draw_stroke(s, scene, st, x, y, w, h);
            }
        }
    });
}

fn draw_stroke(s: &mut DrawScope, scene: &Scene, st: &Mark, x: f32, y: f32, w: f32, h: f32) {
    let lw = (st.width * w.min(h)).max(1.0);
    let (path, filled) = path_of(st, x, y, w, h, lw);
    let color = Color::from_argb(st.color);
    let alpha = st.opacity.clamp(0.0, 1.0);
    let style = |width: f32| if filled { Fill } else { line(width) };
    match st.pen {
        Pen::Pen => named_args!(s.draw_path(&path, color, alpha = alpha, style = style(lw))),
        Pen::Marker => {
            named_args!(s.draw_path(&path, color, alpha = alpha * 0.55, style = style(lw), blend_mode = BlendMode::Multiply))
        }
        Pen::Neon => {
            for (k, a) in [(3.4f32, 0.12f32), (2.2, 0.25), (1.5, 0.45)] {
                named_args!(s.draw_path(&path, color, alpha = alpha * a, style = style(lw * k)));
            }
            named_args!(s.draw_path(&path, color, alpha = alpha, style = style(lw)));
            named_args!(s.draw_path(&path, Color::White, alpha = alpha * 0.85, style = style(lw * 0.35)));
        }
        Pen::Mosaic | Pen::Blur => {
            let blur = st.pen == Pen::Blur;
            let Some(small) = scene.small(blur) else { return };
            // in a layer of its own: the stroke's shape, then the photo made small drawn into it alone
            let size = s.size();
            let mut paint = Paint();
            paint.color = Color::new(0.0, 0.0, 0.0, alpha);
            let bounds = Rect { left: x, top: y, right: x + w, bottom: y + h };
            s.draw_into_canvas(|c| {
                c.with_save_layer(bounds, &paint, |c| {
                    let mut s = DrawScope::over_canvas(c, size, LayoutDirection::Ltr, Density { density: 1.0, font_scale: 1.0 });
                    named_args!(s.draw_path(&path, Color::Black, style = style(lw)));
                    named_args!(s.draw_image_rect(
                        &small,
                        dst_offset = IntOffset::new(x.round() as i32, y.round() as i32),
                        dst_size = IntSize::new(w.round() as i32, h.round() as i32),
                        blend_mode = BlendMode::SrcIn,
                        filter_quality = if blur { FilterQuality::High } else { FilterQuality::None },
                    ));
                });
            });
        }
    }
}

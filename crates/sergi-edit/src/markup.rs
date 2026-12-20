//! Drawing on a photo: strokes of a pen (plain, a highlighter, neon, a mosaic or a blur of what is under it), drawn
//! freely or as a line, an arrow, a box or an ellipse. Only data, in fractions of the picture (so the preview and
//! the saved photo match); the app draws them (with KompozR), over the layers and under the watermark.

/// What a stroke draws with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pen {
    #[default]
    Pen,
    /// See-through, darkening what is under it (text under it stays readable).
    Marker,
    /// A bright line with a glow round it.
    Neon,
    /// What is under it in big squares.
    Mosaic,
    /// What is under it blurred.
    Blur,
}

impl Pen {
    pub const ALL: [Pen; 5] = [Pen::Pen, Pen::Marker, Pen::Neon, Pen::Mosaic, Pen::Blur];

    /// Whether it hides what is under it (no colour of its own; a box or an ellipse of it is filled).
    pub fn hides(self) -> bool {
        matches!(self, Pen::Mosaic | Pen::Blur)
    }
}

/// The shape a stroke makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Where the finger went.
    #[default]
    Free,
    Line,
    Arrow,
    Rect,
    Ellipse,
}

impl Shape {
    pub const ALL: [Shape; 5] = [Shape::Free, Shape::Line, Shape::Arrow, Shape::Rect, Shape::Ellipse];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub pen: Pen,
    pub shape: Shape,
    /// ARGB.
    pub color: u32,
    /// Its width, a fraction of the picture's shorter side.
    pub width: f32,
    /// 0..=1
    pub opacity: f32,
    /// Fractions of the picture's width and height; a shape's start and end (two points), else the finger's path.
    pub points: Vec<(f32, f32)>,
}

/// Points closer than this (a fraction of the picture) aren't kept: a slow finger doesn't pile them up.
const STEP: f32 = 0.002;

impl Stroke {
    /// A stroke begun at `at`.
    pub fn new(pen: Pen, shape: Shape, color: u32, width: f32, opacity: f32, at: (f32, f32)) -> Stroke {
        Stroke { pen, shape, color, width, opacity, points: vec![at] }
    }

    /// Drawn on to `at`: a free stroke gains it, a shape ends there.
    pub fn to(&mut self, at: (f32, f32)) {
        let at = (at.0.clamp(-0.1, 1.1), at.1.clamp(-0.1, 1.1));
        if self.shape != Shape::Free {
            self.points.truncate(1);
            self.points.push(at);
            return;
        }
        let last = *self.points.last().unwrap_or(&at);
        if (at.0 - last.0).hypot(at.1 - last.1) >= STEP {
            self.points.push(at);
        }
    }

    /// Whether it is filled (a box or an ellipse of a pen that hides).
    pub fn filled(&self) -> bool {
        self.pen.hides() && matches!(self.shape, Shape::Rect | Shape::Ellipse)
    }

    /// Its line as points in pixels of a `w` × `h` picture (a box's four sides, an ellipse's round, an arrow's
    /// shaft without its head).
    pub fn outline(&self, w: f32, h: f32) -> Vec<(f32, f32)> {
        let px: Vec<(f32, f32)> = self.points.iter().map(|&(x, y)| (x * w, y * h)).collect();
        let (Some(&a), Some(&b)) = (px.first(), px.last()) else { return px };
        match self.shape {
            Shape::Free | Shape::Line | Shape::Arrow => px,
            Shape::Rect => vec![(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1), (a.0, a.1)],
            Shape::Ellipse => {
                let (cx, cy, rx, ry) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0);
                (0..=48)
                    .map(|i| {
                        let t = i as f32 / 48.0 * std::f32::consts::TAU;
                        (cx + rx * t.cos(), cy + ry * t.sin())
                    })
                    .collect()
            }
        }
    }

    /// Whether the point (`px`, `py`) (pixels of a `w` × `h` picture) touches it, within `reach` pixels more than
    /// half its width.
    pub fn touches(&self, px: f32, py: f32, w: f32, h: f32, reach: f32) -> bool {
        let line = self.outline(w, h);
        if self.filled()
            && let (Some(&a), Some(&b)) = (line.first(), line.get(2))
        {
            let inside = if self.shape == Shape::Rect {
                px >= a.0.min(b.0) && px <= a.0.max(b.0) && py >= a.1.min(b.1) && py <= a.1.max(b.1)
            } else {
                let (p0, p1) = (self.points[0], *self.points.last().unwrap());
                let (cx, cy) = ((p0.0 + p1.0) / 2.0 * w, (p0.1 + p1.1) / 2.0 * h);
                let (rx, ry) = (((p1.0 - p0.0) * w / 2.0).abs().max(1.0), ((p1.1 - p0.1) * h / 2.0).abs().max(1.0));
                ((px - cx) / rx).powi(2) + ((py - cy) / ry).powi(2) <= 1.0
            };
            if inside {
                return true;
            }
        }
        let near = self.width * w.min(h) / 2.0 + reach;
        if line.len() == 1 {
            return (px - line[0].0).hypot(py - line[0].1) <= near;
        }
        line.windows(2).any(|s| to_segment(px, py, s[0], s[1]) <= near)
    }
}

/// How far (`px`, `py`) is from the segment `a`–`b`.
fn to_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    (px - (a.0 + t * dx)).hypot(py - (a.1 + t * dy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_stroke_keeps_its_path_without_piling_up() {
        let mut s = Stroke::new(Pen::Pen, Shape::Free, 0xFFFF0000, 0.01, 1.0, (0.1, 0.1));
        s.to((0.1005, 0.1));
        s.to((0.2, 0.1));
        s.to((0.3, 0.2));
        assert_eq!(s.points, vec![(0.1, 0.1), (0.2, 0.1), (0.3, 0.2)]);
    }

    #[test]
    fn a_shape_keeps_its_start_and_end() {
        let mut s = Stroke::new(Pen::Pen, Shape::Arrow, 0xFFFF0000, 0.01, 1.0, (0.1, 0.1));
        s.to((0.5, 0.5));
        s.to((0.7, 0.2));
        assert_eq!(s.points, vec![(0.1, 0.1), (0.7, 0.2)]);
    }

    #[test]
    fn touching_a_line_and_a_filled_box() {
        let mut line = Stroke::new(Pen::Pen, Shape::Line, 0xFFFF0000, 0.01, 1.0, (0.1, 0.5));
        line.to((0.9, 0.5));
        // a 1000 × 1000 picture: the line is 10 px wide
        assert!(line.touches(500.0, 504.0, 1000.0, 1000.0, 0.0));
        assert!(!line.touches(500.0, 530.0, 1000.0, 1000.0, 10.0));
        let mut boxed = Stroke::new(Pen::Mosaic, Shape::Rect, 0, 0.01, 1.0, (0.2, 0.2));
        boxed.to((0.6, 0.6));
        assert!(boxed.filled());
        assert!(boxed.touches(400.0, 400.0, 1000.0, 1000.0, 0.0));
        // a pen's box is only its sides
        let mut outline = Stroke { pen: Pen::Pen, ..boxed.clone() };
        outline.to((0.6, 0.6));
        assert!(!outline.touches(400.0, 400.0, 1000.0, 1000.0, 0.0));
        assert!(outline.touches(600.0, 400.0, 1000.0, 1000.0, 0.0));
    }

    #[test]
    fn touching_an_ellipse() {
        let mut e = Stroke::new(Pen::Blur, Shape::Ellipse, 0, 0.01, 1.0, (0.2, 0.4));
        e.to((0.8, 0.6));
        assert!(e.touches(500.0, 500.0, 1000.0, 1000.0, 0.0));
        assert!(!e.touches(250.0, 420.0, 1000.0, 1000.0, 0.0));
    }
}

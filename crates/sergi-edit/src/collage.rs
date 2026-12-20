//! A collage: several photos put together into one picture, in a template's cells (each photo covering its cell,
//! moved and zoomed in it) or laid freely as layers; its shape, margins, corners and ground. Only data: the app
//! draws it (with KompozR).

use crate::layers::{Content, Layer};

/// A cell of a template: fractions of the collage's inside (within its margin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A template: its cells, in rows (`down` false) or columns (`down` true), so many in each, the lines' sizes by
/// their weights.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub counts: Vec<usize>,
    pub weights: Vec<f32>,
    pub down: bool,
}

impl Template {
    pub fn len(&self) -> usize {
        self.counts.iter().sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn cells(&self) -> Vec<Cell> {
        let total: f32 = self.weights.iter().sum();
        let mut out = Vec::new();
        let mut at = 0.0;
        for (&count, &weight) in self.counts.iter().zip(&self.weights) {
            let size = weight / total;
            for i in 0..count {
                let along = i as f32 / count as f32;
                let length = 1.0 / count as f32;
                out.push(if self.down {
                    Cell { x: at, y: along, w: size, h: length }
                } else {
                    Cell { x: along, y: at, w: length, h: size }
                });
            }
            at += size;
        }
        out
    }
}

/// `n` split into lines of 1 to 4 (at most 4 lines), every way.
fn splits(n: usize) -> Vec<Vec<usize>> {
    fn go(left: usize, now: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if left == 0 {
            out.push(now.clone());
            return;
        }
        if now.len() == 4 {
            return;
        }
        for k in 1..=left.min(4) {
            now.push(k);
            go(left - k, now, out);
            now.pop();
        }
    }
    let mut out = Vec::new();
    go(n, &mut Vec::new(), &mut out);
    out
}

/// The templates for `n` photos, the tidiest first: rows, the same as columns, and ones with a single photo bigger.
pub fn templates(n: usize) -> Vec<Template> {
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![Template { counts: vec![1], weights: vec![1.0], down: false }];
    }
    let mut ways: Vec<Vec<usize>> = splits(n)
        .into_iter()
        .filter(|s| s.len() > 1 || n <= 3)
        .filter(|s| s.iter().max().unwrap() - s.iter().min().unwrap() <= 2)
        .collect();
    // the evenest, with lines about as many as their photos, first
    let root = (n as f32).sqrt();
    ways.sort_by(|a, b| {
        let score = |s: &Vec<usize>| {
            let spread = (s.iter().max().unwrap() - s.iter().min().unwrap()) as f32;
            spread + (s.len() as f32 - root).abs()
        };
        score(a).total_cmp(&score(b))
    });
    ways.truncate(6);
    let mut out = Vec::new();
    // (a row of three is three lines of one, turned: the same cells are kept once)
    let mut add = |t: Template| {
        let cells = t.cells();
        if !out.iter().any(|o: &Template| o.cells() == cells) {
            out.push(t);
        }
    };
    for s in &ways {
        let even = vec![1.0; s.len()];
        add(Template { counts: s.clone(), weights: even.clone(), down: false });
        add(Template { counts: s.clone(), weights: even, down: true });
        // a line of one photo made bigger
        if s.len() > 1 && s.contains(&1) && s.iter().any(|&c| c > 1) {
            let big: Vec<f32> = s.iter().map(|&c| if c == 1 { 2.0 } else { 1.0 }).collect();
            add(Template { counts: s.clone(), weights: big.clone(), down: false });
            add(Template { counts: s.clone(), weights: big, down: true });
        }
    }
    out.truncate(14);
    out
}

/// A collage's shapes (width : height).
pub const RATIOS: [(u32, u32); 5] = [(1, 1), (4, 5), (3, 4), (9, 16), (16, 9)];

/// How its photos are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The template of that number (of [`templates`] for the photos).
    Grid(usize),
    /// Laid freely, as layers.
    Free,
}

/// What is under the photos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Background {
    /// ARGB.
    Color(u32),
    /// The photo of that number, blurred.
    Blur(usize),
}

/// A photo in a cell: which, zoomed in it (1 = just covering it), moved in the room that leaves (-1..=1 each way:
/// -1 shows its left or top edge, 1 its right or bottom one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub photo: usize,
    pub zoom: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Shot {
    pub fn of(photo: usize) -> Shot {
        Shot { photo, zoom: 1.0, dx: 0.0, dy: 0.0 }
    }

    /// Where a photo of `iw` × `ih` is drawn to cover a cell of `cw` × `ch`: its left, top (from the cell's), width,
    /// height.
    pub fn place(&self, iw: f32, ih: f32, cw: f32, ch: f32) -> (f32, f32, f32, f32) {
        let k = (cw / iw.max(1.0)).max(ch / ih.max(1.0)) * self.zoom.max(1.0);
        let (w, h) = (iw * k, ih * k);
        let (rx, ry) = ((w - cw).max(0.0), (h - ch).max(0.0));
        (-rx / 2.0 * (1.0 + self.dx), -ry / 2.0 * (1.0 + self.dy), w, h)
    }

    #[allow(clippy::too_many_arguments)]
    /// Dragged by (`px`, `py`) (pixels, the way a finger moved) and zoomed by `zoom` in a cell of `cw` × `ch`.
    pub fn moved(&self, px: f32, py: f32, zoom: f32, iw: f32, ih: f32, cw: f32, ch: f32) -> Shot {
        let zoomed = Shot { zoom: (self.zoom * zoom).clamp(1.0, 5.0), ..*self };
        let (_, _, w, h) = zoomed.place(iw, ih, cw, ch);
        let (rx, ry) = ((w - cw).max(0.0), (h - ch).max(0.0));
        // (a finger moving right shows more of the left: the photo moves with it)
        let step = |room: f32, by: f32, at: f32| if room > 0.5 { (at - 2.0 * by / room).clamp(-1.0, 1.0) } else { 0.0 };
        Shot { dx: step(rx, px, zoomed.dx), dy: step(ry, py, zoomed.dy), ..zoomed }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collage {
    /// The photos' files.
    pub photos: Vec<String>,
    pub layout: Layout,
    /// Of [`RATIOS`].
    pub ratio: usize,
    /// The outer margin and the space between photos, fractions of the collage's shorter side (0..=0.1).
    pub margin: f32,
    pub spacing: f32,
    /// The cells' corners, a fraction of the collage's shorter side (0..=0.1), the same for every cell (no more than
    /// half of a cell's shorter side).
    pub radius: f32,
    pub background: Background,
    /// A grid's cells' photos, one for each cell.
    pub shots: Vec<Shot>,
    /// The photos laid freely.
    pub free: Vec<Layer>,
}

impl Collage {
    pub fn new(photos: Vec<String>) -> Collage {
        let n = photos.len();
        let free = scatter(&photos);
        Collage {
            photos,
            layout: Layout::Grid(0),
            ratio: 0,
            margin: 0.02,
            spacing: 0.02,
            radius: 0.0,
            background: Background::Color(0xFFFFFFFF),
            shots: (0..n).map(Shot::of).collect(),
            free,
        }
    }

    pub fn templates(&self) -> Vec<Template> {
        templates(self.photos.len())
    }

    /// The grid's template (none for a free layout).
    pub fn template(&self) -> Option<Template> {
        match self.layout {
            Layout::Grid(i) => {
                let all = self.templates();
                all.get(i).or(all.first()).cloned()
            }
            Layout::Free => None,
        }
    }

    /// Its width and height for `long` pixels on its longer side.
    pub fn size(&self, long: f32) -> (f32, f32) {
        let (w, h) = RATIOS[self.ratio.min(RATIOS.len() - 1)];
        let (w, h) = (w as f32, h as f32);
        if w >= h { (long, long * h / w) } else { (long * w / h, long) }
    }

    /// A cell's left, top, right, bottom in a collage of `w` × `h` pixels: in its margin, the space between it and
    /// its neighbours.
    pub fn cell_rect(&self, c: Cell, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let short = w.min(h);
        let (m, gap) = (self.margin * short, self.spacing * short);
        let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
        let edge = |at: f32, inside: f32, start: bool| {
            let p = m + at * inside;
            let outer = if start { at <= 1e-4 } else { at >= 1.0 - 1e-4 };
            if outer { p } else if start { p + gap / 2.0 } else { p - gap / 2.0 }
        };
        (edge(c.x, iw, true), edge(c.y, ih, true), edge(c.x + c.w, iw, false), edge(c.y + c.h, ih, false))
    }

    /// The corners' radius in pixels of a cell `cw` × `ch` in a collage of `w` × `h`.
    pub fn corner(&self, cw: f32, ch: f32, w: f32, h: f32) -> f32 {
        (self.radius * w.min(h)).min(cw.min(ch) / 2.0).max(0.0)
    }

    /// Changed to the template of number `i`: the cells keep their photos where they can, new ones take the rest.
    pub fn with_template(&self, i: usize) -> Collage {
        let n = templates(self.photos.len()).get(i).map_or(0, Template::len);
        let mut shots = self.shots.clone();
        shots.truncate(n);
        while shots.len() < n {
            shots.push(Shot::of(shots.len() % self.photos.len().max(1)));
        }
        Collage { layout: Layout::Grid(i), shots, ..self.clone() }
    }

    /// Cells `a` and `b`'s photos changed over.
    pub fn swapped(&self, a: usize, b: usize) -> Collage {
        let mut c = self.clone();
        if a < c.shots.len() && b < c.shots.len() {
            let (pa, pb) = (c.shots[a].photo, c.shots[b].photo);
            c.shots[a] = Shot::of(pb);
            c.shots[b] = Shot::of(pa);
        }
        c
    }

    /// Cell `cell` showing the photo at `path` (added to the photos if new); the free layout's copy of the photo it
    /// had too.
    pub fn replaced(&self, cell: usize, path: &str) -> Collage {
        let mut c = self.clone();
        let Some(old) = c.shots.get(cell).map(|s| s.photo) else { return c };
        let photo = match c.photos.iter().position(|p| p == path) {
            Some(i) => i,
            None => {
                c.photos.push(path.to_string());
                c.photos.len() - 1
            }
        };
        c.shots[cell] = Shot::of(photo);
        let old_path = self.photos.get(old).cloned().unwrap_or_default();
        for l in &mut c.free {
            if let Content::Photo { path: p, .. } = &mut l.content
                && *p == old_path
            {
                *p = path.to_string();
            }
        }
        c
    }
}

/// The photos laid freely at first: a little turned, spread over the collage.
pub fn scatter(photos: &[String]) -> Vec<Layer> {
    let n = photos.len().max(1);
    let cols = (n as f32).sqrt().ceil() as usize;
    let rows = n.div_ceil(cols);
    let turns = [-6.0, 4.0, -3.0, 7.0, -5.0, 3.0, -7.0, 5.0, -4.0];
    photos
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (c, r) = (i % cols, i / cols);
            let mut l = Layer::new(Content::Photo { path: p.clone(), feather: 0.0 }, 0.95 / cols as f32);
            l.x = (c as f32 + 0.5) / cols as f32;
            l.y = (r as f32 + 0.5) / rows as f32;
            l.turn = turns[i % turns.len()];
            l
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_hold_their_photos_and_fill_the_whole() {
        for n in 2..=9 {
            let all = templates(n);
            assert!(all.len() >= 2, "{n}: {}", all.len());
            for t in &all {
                assert_eq!(t.len(), n);
                let area: f32 = t.cells().iter().map(|c| c.w * c.h).sum();
                assert!((area - 1.0).abs() < 1e-4, "{n} {t:?}: {area}");
            }
        }
    }

    #[test]
    fn no_two_templates_look_the_same() {
        for n in 2..=9 {
            let all: Vec<Vec<Cell>> = templates(n).iter().map(Template::cells).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(!all[i + 1..].contains(a), "{n}: template {i} again");
            }
        }
    }

    #[test]
    fn two_photos_side_by_side_or_stacked() {
        let all = templates(2);
        let cells: Vec<Vec<Cell>> = all.iter().map(Template::cells).collect();
        assert!(cells.contains(&vec![Cell { x: 0.0, y: 0.0, w: 1.0, h: 0.5 }, Cell { x: 0.0, y: 0.5, w: 1.0, h: 0.5 }]));
        assert!(cells.contains(&vec![Cell { x: 0.0, y: 0.0, w: 0.5, h: 1.0 }, Cell { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }]));
    }

    #[test]
    fn cells_keep_the_margin_and_the_space_between() {
        let mut c = Collage::new(vec!["a".into(), "b".into()]);
        c.margin = 0.1;
        c.spacing = 0.04;
        let t = Template { counts: vec![2], weights: vec![1.0], down: false };
        let cells = t.cells();
        let a = c.cell_rect(cells[0], 1000.0, 1000.0);
        let b = c.cell_rect(cells[1], 1000.0, 1000.0);
        assert_eq!(a, (100.0, 100.0, 480.0, 900.0));
        assert_eq!(b, (520.0, 100.0, 900.0, 900.0));
    }

    #[test]
    fn a_shot_covers_its_cell_and_moves_within_it() {
        let s = Shot::of(0);
        // a wide photo in a square cell: as tall as the cell, its middle shown
        assert_eq!(s.place(200.0, 100.0, 100.0, 100.0), (-50.0, 0.0, 200.0, 100.0));
        // dragged right as far as it goes: its left edge shown
        let m = s.moved(500.0, 0.0, 1.0, 200.0, 100.0, 100.0, 100.0);
        assert_eq!(m.dx, -1.0);
        assert_eq!(m.place(200.0, 100.0, 100.0, 100.0).0, 0.0);
        // no room up and down: stays
        assert_eq!(s.moved(0.0, 40.0, 1.0, 200.0, 100.0, 100.0, 100.0).dy, 0.0);
        // never smaller than covering
        assert_eq!(s.moved(0.0, 0.0, 0.2, 200.0, 100.0, 100.0, 100.0).zoom, 1.0);
    }

    #[test]
    fn a_new_template_keeps_photos_and_fills_new_cells() {
        let c = Collage::new(vec!["a".into(), "b".into(), "c".into()]);
        let mut c = c.swapped(0, 2);
        c.shots[1].zoom = 2.0;
        let d = c.with_template(1);
        assert_eq!(d.shots.iter().map(|s| s.photo).collect::<Vec<_>>(), vec![2, 1, 0]);
        assert_eq!(d.shots[1].zoom, 2.0);
    }

    #[test]
    fn replacing_adds_the_photo_once() {
        let c = Collage::new(vec!["a".into(), "b".into()]).replaced(1, "z");
        assert_eq!(c.photos, vec!["a", "b", "z"]);
        assert_eq!(c.shots[1].photo, 2);
        assert!(c.free.iter().any(|l| l.content == Content::Photo { path: "z".into(), feather: 0.0 }));
        assert_eq!(c.replaced(0, "z").shots[0].photo, 2);
    }

    #[test]
    fn every_cell_has_the_same_corners() {
        let mut c = Collage::new(vec!["a".into(), "b".into(), "c".into()]);
        c.radius = 0.05;
        assert_eq!(c.corner(300.0, 400.0, 1000.0, 1200.0), 50.0);
        assert_eq!(c.corner(600.0, 700.0, 1000.0, 1200.0), 50.0);
        // (never more than a small cell's half)
        assert_eq!(c.corner(60.0, 400.0, 1000.0, 1200.0), 30.0);
    }

    #[test]
    fn sizes_follow_the_ratio() {
        let mut c = Collage::new(vec!["a".into(), "b".into()]);
        c.ratio = 3; // 9:16
        assert_eq!(c.size(1600.0), (900.0, 1600.0));
        c.ratio = 4; // 16:9
        assert_eq!(c.size(1600.0), (1600.0, 900.0));
    }
}

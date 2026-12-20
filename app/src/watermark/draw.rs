//! Drawing a watermark with KompozR's DrawScope: the frame's size from the photo's (every measure a fraction of the
//! photo's shorter side, so any size and shape looks alike), then the background, the photo, the texts and marks.

use super::designs::{Bg, Design, Face, Layout, Ornament};
use super::{Fonts, Lines};
use ::image::RgbaImage;
use sergi_edit::watermark::{Align, Badge, Font, Place, Settings, Theme, Watermark};
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;

/// The photo as the drawing uses it: itself, a tiny copy (stretched, it is the photo blurred), its main colour.
#[derive(Clone)]
pub struct Scene {
    pub photo: ImageBitmap,
    pub tiny: ImageBitmap,
    pub average: Color,
    /// The photo made small for a mosaic and for a blur (made when first asked for).
    hidden: std::rc::Rc<std::cell::RefCell<[Option<ImageBitmap>; 2]>>,
}

impl Scene {
    pub fn of(img: &RgbaImage) -> Option<Scene> {
        let photo = ImageBitmap::from_pixels(img.width() as i32, img.height() as i32, img.as_raw().clone())?;
        let small = sergi_edit::render(img, &sergi_edit::EditStack::default(), Some(24));
        let n = (small.width() * small.height()).max(1) as f32;
        let (mut r, mut g, mut b) = (0.0, 0.0, 0.0);
        for p in small.pixels() {
            r += p[0] as f32;
            g += p[1] as f32;
            b += p[2] as f32;
        }
        let average = Color::new(r / n / 255.0, g / n / 255.0, b / n / 255.0, 1.0);
        let tiny = ImageBitmap::from_pixels(small.width() as i32, small.height() as i32, small.into_raw())?;
        Some(Scene { photo, tiny, average, hidden: Default::default() })
    }

    /// The photo made small: in `side` squares at most across (a mosaic's, a blur's), drawn bigger to hide it.
    pub fn small(&self, blur: bool) -> Option<ImageBitmap> {
        let i = blur as usize;
        if let Some(b) = &self.hidden.borrow()[i] {
            return Some(b.clone());
        }
        let b = crate::collage::shrunk(&self.photo, if blur { 56 } else { 32 })?;
        self.hidden.borrow_mut()[i] = Some(b.clone());
        Some(b)
    }

    pub fn size(&self) -> (f32, f32) {
        (self.photo.width() as f32, self.photo.height() as f32)
    }
}

/// The whole picture's size and where the photo is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn size_factor(s: &Settings) -> f32 {
    [0.8, 1.0, 1.25][s.size.min(2) as usize]
}

fn border_factor(s: &Settings) -> f32 {
    [0.55, 1.0, 1.6][s.border.min(2) as usize]
}

/// The frame `design` makes of a photo `pw` × `ph`.
pub fn frame(design: &Design, s: &Settings, pw: f32, ph: f32) -> Frame {
    let u = pw.min(ph);
    let (k, b) = (size_factor(s), border_factor(s));
    // (left, top, right, bottom)
    let (l, t, r, bo) = match design.layout {
        Layout::Bar | Layout::BarCentered | Layout::Block => (0.0, 0.0, 0.0, 0.12 * u * k),
        Layout::FloatingBar | Layout::Over | Layout::Plate | Layout::Stamp => (0.0, 0.0, 0.0, 0.0),
        Layout::Frame => {
            let side = 0.045 * u * b;
            (side, side, side, side + 0.10 * u * k)
        }
        Layout::FrameTwo => {
            let side = 0.035 * u * b;
            (side, side + 0.06 * u * k, side, side + 0.08 * u * k)
        }
        Layout::Film => {
            let side = 0.12 * u * b;
            (side, 0.0, side, 0.0)
        }
        Layout::FilmFrame => {
            let side = 0.05 * u * b;
            (side, 0.07 * u * k, side, 0.08 * u * k)
        }
        Layout::Instant => {
            let side = 0.06 * u * b;
            (side, side, side, side + 0.2 * u * k)
        }
        Layout::Postcard => {
            let side = 0.05 * u * b;
            (side, side, side, side + 0.16 * u * k)
        }
        Layout::Minimal => {
            let side = 0.05 * u * b;
            (side, side, side, side + 0.09 * u * k)
        }
        Layout::Season(_) => {
            let side = 0.08 * u * b;
            (side, side, side, side + 0.10 * u * k)
        }
    };
    Frame { width: pw + l + r, height: ph + t + bo, x: l, y: t, w: pw, h: ph }
}

const WHITE: Color = Color::from_argb(0xFFFFFFFF);
const NIGHT: Color = Color::from_argb(0xFF121212);
const INK: Color = Color::from_argb(0xFF1C1C1E);
const GREY: Color = Color::from_argb(0xFF8A8A8E);

fn fade(c: Color, a: f32) -> Color {
    Color::new(c.red(), c.green(), c.blue(), c.alpha() * a)
}

/// The design's colours under the settings' theme: (background, ink, second lines, accent).
fn colors(d: &Design, s: &Settings, average: Color) -> (Bg, Color, Color, Color) {
    let over = matches!(d.layout, Layout::Over | Layout::Stamp);
    match s.theme {
        Theme::Design => (d.bg, d.ink, d.sub, d.accent),
        _ if over => (d.bg, d.ink, d.sub, d.accent),
        Theme::Light => (Bg::Solid(WHITE), INK, GREY, d.accent),
        Theme::Dark => (Bg::Solid(NIGHT), WHITE, GREY, d.accent),
        Theme::Photo => {
            let dark = average.luminance() < 0.45;
            let (ink, sub) = if dark { (WHITE, fade(WHITE, 0.7)) } else { (INK, fade(INK, 0.6)) };
            (Bg::Solid(average), ink, sub, if dark { WHITE } else { INK })
        }
    }
}

/// Lays text out and draws it; sizes in px (the frame's).
struct Pen<'m> {
    measurer: &'m TextMeasurer,
    fonts: &'m Fonts,
    face: Face,
    /// A downloaded family written in place of the face.
    custom: Option<FontFamily>,
    /// What every size is multiplied by: below 1 where the texts wouldn't fit side by side.
    scale: std::cell::Cell<f32>,
}

#[derive(Clone, Copy)]
enum Weight {
    Regular,
    Medium,
    Bold,
}

impl Pen<'_> {
    fn family(&self, face: Face) -> FontFamily {
        if face == self.face
            && let Some(f) = &self.custom
        {
            return f.clone();
        }
        match face {
            Face::Sans => self.fonts.sans.clone(),
            Face::Condensed => self.fonts.condensed.clone(),
            Face::Serif => self.fonts.serif.clone(),
            Face::Mono => self.fonts.mono.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_in(&self, face: Face, text: &str, px: f32, weight: Weight, color: Color, spacing: f32, italic: bool) -> TextLayoutResult {
        let weight = match (face, weight) {
            (f, Weight::Bold) if f == self.face && self.custom.is_some() => FontWeight::Bold,
            (f, _) if f == self.face && self.custom.is_some() => FontWeight::Normal,
            (Face::Sans, Weight::Medium) => FontWeight::Medium,
            (Face::Sans, Weight::Bold) => FontWeight::SemiBold,
            (Face::Condensed, _) => FontWeight::SemiBold,
            (Face::Mono, _) => FontWeight::Medium,
            _ => FontWeight::Normal,
        };
        let style = TextStyle {
            color,
            font_size: (px * self.scale.get()).sp(),
            font_weight: Some(weight),
            font_style: italic.then_some(FontStyle::Italic),
            font_family: Some(self.family(face)),
            letter_spacing: spacing.em(),
            ..TextStyle::Default
        };
        self.measurer.measure_with(
            text.to_string(),
            style,
            TextOverflow::Clip,
            false,
            1,
            Vec::new(),
            Constraints::default(),
            LayoutDirection::Ltr,
            Density { density: 1.0, font_scale: 1.0 },
            self.measurer.default_font_family_resolver().clone(),
            false,
        )
    }

    fn lay(&self, text: &str, px: f32, weight: Weight, color: Color) -> TextLayoutResult {
        self.lay_in(self.face, text, px, weight, color, 0.0, false)
    }

    /// A text's width at its size (this scale).
    fn w(&self, text: &str, px: f32, weight: Weight) -> f32 {
        if text.is_empty() { 0.0 } else { width(&self.lay(text, px, weight, Color::Black)) }
    }

    /// Makes what is `need` wide fit in `room` (smaller, never larger); from the full size.
    fn fit(&self, need: f32, room: f32) {
        if need > room && need > 0.0 && room > 0.0 {
            self.scale.set(self.scale.get() * room / need * 0.97);
        }
    }
}

fn width(r: &TextLayoutResult) -> f32 {
    r.size.width as f32
}

fn height(r: &TextLayoutResult) -> f32 {
    r.size.height as f32
}

fn put(scope: &mut DrawScope, r: &TextLayoutResult, x: f32, y: f32, shadow: Option<Shadow>) {
    scope.draw_text_with(r, Color::Unspecified, Offset::new(x, y), f32::NAN, shadow, None, None, BlendMode::SrcOver);
}

/// Texts stacked in a column: each laid out, their x by `align` within `x0..x1`, the whole centred on `cy`.
#[allow(clippy::too_many_arguments)]
fn column(scope: &mut DrawScope, rows: &[TextLayoutResult], x0: f32, x1: f32, cy: f32, gap: f32, align: Align, shadow: Option<Shadow>) {
    let rows: Vec<&TextLayoutResult> = rows.iter().filter(|r| r.size.width > 0).collect();
    let total: f32 = rows.iter().map(|r| height(r)).sum::<f32>() + gap * rows.len().saturating_sub(1) as f32;
    let mut y = cy - total / 2.0;
    for r in rows {
        let x = match align {
            Align::Start => x0,
            Align::Center => (x0 + x1 - width(r)) / 2.0,
            Align::End => x1 - width(r),
        };
        put(scope, r, x, y, shadow.clone());
        y += height(r) + gap;
    }
}

fn fill_bg(scope: &mut DrawScope, bg: Bg, scene: &Scene, x: f32, y: f32, w: f32, h: f32) {
    let (top_left, size) = (Offset::new(x, y), Size::new(w, h));
    match bg {
        Bg::Solid(c) => named_args!(scope.draw_rect(c, top_left = top_left, size = size)),
        Bg::Vertical(a, b) => {
            let brush = Brush::vertical_gradient(&[a, b], y, y + h, TileMode::Clamp);
            named_args!(scope.draw_rect(brush, top_left = top_left, size = size))
        }
        Bg::Diagonal(a, b) => {
            let brush = Brush::linear_gradient(&[a, b], Offset::new(x, y), Offset::new(x + w, y + h), TileMode::Clamp);
            named_args!(scope.draw_rect(brush, top_left = top_left, size = size))
        }
        Bg::Blur(light) => {
            // the tiny copy stretched over it (a little past its edges, which a stretch leaves soft)
            let (tw, th) = (scene.tiny.width() as f32, scene.tiny.height() as f32);
            let cover = (w / tw).max(h / th) * 1.15;
            let (dw, dh) = (tw * cover, th * cover);
            named_args!(scope.draw_image_rect(
                &scene.tiny,
                dst_offset = IntOffset::new((x + (w - dw) / 2.0) as i32, (y + (h - dh) / 2.0) as i32),
                dst_size = IntSize::new(dw as i32, dh as i32),
            ));
            let veil = if light { fade(WHITE, 0.55) } else { fade(Color::Black, 0.45) };
            named_args!(scope.draw_rect(veil, top_left = top_left, size = size));
        }
    }
}

/// Our badge: an aperture-like mark (or the signature in its place).
#[allow(clippy::too_many_arguments)]
fn badge(scope: &mut DrawScope, pen: &Pen, lines: &Lines, s: &Settings, accent: Color, ink: Color, cx: f32, cy: f32, r: f32) -> f32 {
    match s.badge {
        Badge::None => 0.0,
        Badge::Signature if !lines.signature.is_empty() => {
            let t = pen.lay_in(Face::Serif, &lines.signature, r * 2.2, Weight::Regular, ink, 0.0, true);
            put(scope, &t, cx - width(&t) / 2.0, cy - height(&t) / 2.0, None);
            width(&t)
        }
        _ => {
            let center = Offset::new(cx, cy);
            named_args!(scope.draw_circle(accent, radius = r, center = center));
            named_args!(scope.draw_circle(WHITE, radius = r * 0.62, center = center));
            // six blades: a ring of small dots
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::TAU / 6.0;
                let p = Offset::new(cx + a.cos() * r * 0.36, cy + a.sin() * r * 0.36);
                named_args!(scope.draw_circle(accent, radius = r * 0.16, center = p));
            }
            r * 2.0
        }
    }
}

/// A little pseudo-random sequence (the same for a design each time).
struct Seed(u32);

impl Seed {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn star(cx: f32, cy: f32, r: f32, points: usize, inner: f32, turn: f32) -> Path {
    let mut p = Path::new();
    for i in 0..points * 2 {
        let a = turn + i as f32 * std::f32::consts::PI / points as f32 - std::f32::consts::FRAC_PI_2;
        let rr = if i % 2 == 0 { r } else { r * inner };
        let (x, y) = (cx + a.cos() * rr, cy + a.sin() * rr);
        if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
    }
    p.close();
    p
}

fn heart(cx: f32, cy: f32, r: f32) -> Path {
    let mut p = Path::new();
    p.move_to(cx, cy + r * 0.9);
    p.cubic_to(cx - r * 1.4, cy - r * 0.1, cx - r * 0.7, cy - r * 1.1, cx, cy - r * 0.45);
    p.cubic_to(cx + r * 0.7, cy - r * 1.1, cx + r * 1.4, cy - r * 0.1, cx, cy + r * 0.9);
    p.close();
    p
}

fn leaf(cx: f32, cy: f32, r: f32, turn: f32) -> Path {
    let (dx, dy) = (turn.cos() * r, turn.sin() * r);
    let (nx, ny) = (-dy * 0.55, dx * 0.55);
    let mut p = Path::new();
    p.move_to(cx - dx, cy - dy);
    p.quadratic_to(cx + nx, cy + ny, cx + dx, cy + dy);
    p.quadratic_to(cx - nx, cy - ny, cx - dx, cy - dy);
    p.close();
    p
}

/// Ornaments scattered over the frame's margins (not the photo).
fn ornaments(scope: &mut DrawScope, kind: Ornament, f: &Frame, accent: Color, seed: u32) {
    let u = f.w.min(f.h);
    let mut rnd = Seed(seed.wrapping_mul(2_654_435_761));
    let palette = [accent, Color::from_argb(0xFFFFB627), Color::from_argb(0xFF1FA39A), Color::from_argb(0xFFE8457A), Color::from_argb(0xFF3A8DDE)];
    let count = 70;
    for _ in 0..count {
        let (x, y) = (rnd.next() * f.width, rnd.next() * f.height);
        // only in the margins
        let inside = x > f.x - u * 0.01 && x < f.x + f.w + u * 0.01 && y > f.y - u * 0.01 && y < f.y + f.h + u * 0.01;
        if inside {
            continue;
        }
        let r = u * (0.006 + rnd.next() * 0.014);
        let turn = rnd.next() * std::f32::consts::TAU;
        let alpha = 0.55 + rnd.next() * 0.45;
        match kind {
            Ornament::Snow => {
                let path = star(x, y, r, 6, 0.35, turn);
                named_args!(scope.draw_path(&path, fade(accent, alpha)));
            }
            Ornament::Stars => {
                let path = star(x, y, r, 5, 0.45, turn * 0.2);
                named_args!(scope.draw_path(&path, fade(accent, alpha)));
            }
            Ornament::Leaves => {
                let c = [Color::from_argb(0xFFD9822B), Color::from_argb(0xFFB5452B), Color::from_argb(0xFFE3B23C)][(rnd.next() * 3.0) as usize % 3];
                let path = leaf(x, y, r * 1.4, turn);
                named_args!(scope.draw_path(&path, fade(c, alpha)));
            }
            Ornament::Hearts => {
                let path = heart(x, y, r);
                named_args!(scope.draw_path(&path, fade(accent, alpha)));
            }
            Ornament::Confetti => {
                let c = palette[(rnd.next() * 5.0) as usize % 5];
                let path = leaf(x, y, r, turn);
                named_args!(scope.draw_path(&path, fade(c, alpha)));
            }
        }
    }
}

/// Draws `wm` over the scene's photo, in the frame's px (the scope's origin its top left).
pub fn draw(
    scope: &mut DrawScope,
    measurer: &TextMeasurer,
    fonts: &Fonts,
    scene: &Scene,
    lines: &Lines,
    wm: &Watermark,
    after_photo: &mut dyn FnMut(&mut DrawScope, &Frame),
) {
    let Some(d) = super::designs::design(wm.design) else { return };
    let s = &wm.settings;
    let (pw, ph) = scene.size();
    let f = frame(&d, s, pw, ph);
    let u = pw.min(ph);
    let k = size_factor(s);
    let (bg, ink, sub, accent) = colors(&d, s, scene.average);
    let face = match s.font {
        Font::Design => d.face,
        Font::Sans => Face::Sans,
        Font::Condensed => Face::Condensed,
        Font::Serif => Face::Serif,
        Font::Mono => Face::Mono,
    };
    let custom = s.custom_font.as_deref().and_then(|n| crate::gfonts::font_family(n, true));
    let pen = Pen { measurer, fonts, face, custom, scale: std::cell::Cell::new(1.0) };
    let (big, small) = (0.034 * u * k, 0.024 * u * k);
    let alpha = s.opacity.clamp(0.0, 1.0);
    // the background, then the photo
    let over = matches!(d.layout, Layout::Over | Layout::Plate | Layout::Stamp | Layout::FloatingBar);
    if !over {
        fill_bg(scope, bg, scene, 0.0, 0.0, f.width, f.height);
    }
    named_args!(scope.draw_image_rect(
        &scene.photo,
        dst_offset = IntOffset::new(f.x.round() as i32, f.y.round() as i32),
        dst_size = IntSize::new(f.w.round() as i32, f.h.round() as i32),
    ));
    after_photo(scope, &f);
    let pad = 0.045 * u;
    // the margin under the photo: its top and middle
    let below_top = f.y + f.h;
    let below_mid = (below_top + f.height) / 2.0;
    match d.layout {
        Layout::Bar | Layout::Frame | Layout::Season(_) => {
            if let Layout::Season(o) = d.layout {
                ornaments(scope, o, &f, accent, wm.design as u32 + 7);
            }
            let (x0, x1) = (f.x + pad * 0.6, f.x + f.w - pad * 0.6);
            let lw = pen.w(&lines.title, big, Weight::Bold).max(pen.w(&lines.time, small, Weight::Regular));
            let rw = pen.w(&lines.exposure, big * 0.9, Weight::Medium).max(pen.w(&lines.place, small, Weight::Regular));
            pen.fit(lw + rw + pad * 1.8 + big * 1.2, x1 - x0);
            let (big, small) = (big * pen.scale.get(), small * pen.scale.get());
            pen.scale.set(1.0);
            let left = [pen.lay(&lines.title, big, Weight::Bold, ink), pen.lay(&lines.time, small, Weight::Regular, sub)];
            column(scope, &left, x0, x1, below_mid, small * 0.35, Align::Start, None);
            let right = [pen.lay(&lines.exposure, big * 0.9, Weight::Medium, ink), pen.lay(&lines.place, small, Weight::Regular, sub)];
            let rw = right.iter().map(width).fold(0.0, f32::max);
            column(scope, &right, x1 - rw, x1, below_mid, small * 0.35, Align::Start, None);
            // the badge and a thin line before the right column
            if rw > 0.0 {
                let line_x = x1 - rw - pad * 0.5;
                let lh = big * 1.6;
                named_args!(scope.draw_rect(fade(sub, 0.6), top_left = Offset::new(line_x, below_mid - lh / 2.0), size = Size::new((u * 0.002).max(1.0), lh)));
                badge(scope, &pen, lines, s, accent, ink, line_x - pad * 0.4 - big * 0.55, below_mid, big * 0.55);
            } else {
                badge(scope, &pen, lines, s, accent, ink, x1 - big * 0.55, below_mid, big * 0.55);
            }
        }
        Layout::BarCentered => {
            let (x0, x1) = (f.x + pad, f.x + f.w - pad);
            let second = [lines.exposure.as_str(), lines.time.as_str(), lines.place.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("   ");
            let need = pen.w(&lines.title, big, Weight::Bold).max(pen.w(&second, small, Weight::Regular));
            pen.fit(need, x1 - x0);
            let rows = [pen.lay(&lines.title, big, Weight::Bold, ink), pen.lay(&second, small, Weight::Regular, sub)];
            column(scope, &rows, x0, x1, below_mid, small * 0.4, s.align, None);
        }
        Layout::Block => {
            let block_w = f.w * 0.36;
            named_args!(scope.draw_rect(accent, top_left = Offset::new(0.0, below_top), size = Size::new(block_w, f.height - below_top)));
            let on_block = if accent.luminance() < 0.5 { WHITE } else { INK };
            let second = [lines.time.as_str(), lines.place.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("  ");
            let left_ratio = pen.w(&lines.title, big, Weight::Bold) / (block_w - pad * 1.2);
            let right_ratio = pen.w(&lines.exposure, big * 0.85, Weight::Medium).max(pen.w(&second, small, Weight::Regular)) / (f.width - block_w - pad * 1.2);
            pen.fit(left_ratio.max(right_ratio), 1.0);
            let t = [pen.lay(&lines.title, big, Weight::Bold, on_block)];
            column(scope, &t, pad * 0.6, block_w - pad * 0.6, below_mid, 0.0, Align::Start, None);
            let right = [pen.lay(&lines.exposure, big * 0.85, Weight::Medium, ink), pen.lay(&[lines.time.as_str(), lines.place.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("  "), small, Weight::Regular, sub)];
            column(scope, &right, block_w + pad * 0.6, f.width - pad * 0.6, below_mid, small * 0.35, Align::End, None);
        }
        Layout::FloatingBar => {
            let bh = 0.1 * u * k;
            let (bx, bw) = (pad * 0.9, f.w - pad * 1.8);
            let by = f.h - bh - pad * 0.9;
            fill_bg(scope, bg, scene, bx, by, bw, bh);
            named_args!(scope.draw_rect(accent, top_left = Offset::new(bx, by), size = Size::new(u * 0.008, bh)));
            let mid = by + bh / 2.0;
            let lw = pen.w(&lines.title, big * 0.9, Weight::Bold).max(pen.w(&lines.exposure, small * 0.9, Weight::Regular));
            let rw = pen.w(&lines.time, small, Weight::Medium).max(pen.w(&lines.place, small * 0.9, Weight::Regular));
            pen.fit(lw + rw + pad, bw - pad * 1.2);
            let left = [pen.lay(&lines.title, big * 0.9, Weight::Bold, ink), pen.lay(&lines.exposure, small * 0.9, Weight::Regular, sub)];
            column(scope, &left, bx + pad * 0.6, bx + bw, mid, small * 0.3, Align::Start, None);
            let right = [pen.lay(&lines.time, small, Weight::Medium, ink), pen.lay(&lines.place, small * 0.9, Weight::Regular, sub)];
            column(scope, &right, bx, bx + bw - pad * 0.6, mid, small * 0.3, Align::End, None);
        }
        Layout::FrameTwo => {
            let top_mid = f.y / 2.0;
            let top = pen.w(&lines.time, small, Weight::Medium) + pen.w(&lines.place, small, Weight::Regular);
            let bottom = pen.w(&lines.title, big, Weight::Bold) + pen.w(&lines.exposure, small * 1.05, Weight::Medium);
            pen.fit(top.max(bottom) + pad, f.w);
            let t = [pen.lay(&lines.time, small, Weight::Medium, ink)];
            column(scope, &t, f.x, f.x + f.w, top_mid, 0.0, Align::Start, None);
            let p = [pen.lay(&lines.place, small, Weight::Regular, sub)];
            column(scope, &p, f.x, f.x + f.w, top_mid, 0.0, Align::End, None);
            let l = [pen.lay(&lines.title, big, Weight::Bold, ink)];
            column(scope, &l, f.x, f.x + f.w, below_mid, 0.0, Align::Start, None);
            let r = [pen.lay(&lines.exposure, small * 1.05, Weight::Medium, ink)];
            column(scope, &r, f.x, f.x + f.w, below_mid, 0.0, Align::End, None);
        }
        Layout::Film => {
            // the holes down both margins
            let side = f.x;
            let (hw, hh) = (side * 0.32, side * 0.22);
            let step = hh * 2.1;
            let n = (f.height / step) as i32;
            let start = (f.height - n as f32 * step) / 2.0 + (step - hh) / 2.0;
            for i in 0..n {
                let y = start + i as f32 * step;
                for x in [side * 0.5 - hw / 2.0, f.width - side * 0.5 - hw / 2.0] {
                    named_args!(scope.draw_round_rect(
                        Color::from_argb(0xFF000000),
                        top_left = Offset::new(x, y),
                        size = Size::new(hw, hh),
                        corner_radius = CornerRadius::new(hh * 0.25, hh * 0.25),
                    ));
                    named_args!(scope.draw_round_rect(
                        fade(WHITE, 0.08),
                        top_left = Offset::new(x, y),
                        size = Size::new(hw, hh * 0.3),
                        corner_radius = CornerRadius::new(hh * 0.25, hh * 0.25),
                    ));
                }
            }
            // texts turned along the margins (outside the holes)
            let text_x_left = side * 0.13;
            let text_x_right = f.width - side * 0.13;
            let left = pen.lay(&lines.time, small * 0.9, Weight::Regular, ink);
            let pivot = Offset::new(text_x_left, f.height * 0.08);
            scope.rotate_with(90.0, pivot, |s| put(s, &left, pivot.x, pivot.y - height(&left) / 2.0, None));
            let exp = pen.lay(&lines.exposure, small * 0.9, Weight::Regular, sub);
            let pivot = Offset::new(text_x_left, f.height * 0.58);
            scope.rotate_with(90.0, pivot, |s| put(s, &exp, pivot.x, pivot.y - height(&exp) / 2.0, None));
            let title = pen.lay(&lines.title, small, Weight::Bold, ink);
            let pivot = Offset::new(text_x_right, f.height * 0.08);
            scope.rotate_with(90.0, pivot, |s| put(s, &title, pivot.x, pivot.y - height(&title) / 2.0, None));
            let number = pen.lay("12 ▸", small * 1.2, Weight::Bold, accent);
            let pivot = Offset::new(text_x_right, f.height * 0.86);
            scope.rotate_with(90.0, pivot, |s| put(s, &number, pivot.x, pivot.y - height(&number) / 2.0, None));
        }
        Layout::FilmFrame => {
            let arrows = pen.lay("▶ ▶", small * 0.9, Weight::Bold, accent);
            put(scope, &arrows, f.x, f.y / 2.0 - height(&arrows) / 2.0, None);
            let p = [pen.lay(&lines.place, small * 0.9, Weight::Regular, sub)];
            column(scope, &p, f.x, f.x + f.w, f.y / 2.0, 0.0, Align::End, None);
            let (x0, x1) = (f.x, f.x + f.w);
            let sides = pen.w(&lines.time, small, Weight::Regular).max(pen.w(&lines.exposure, small, Weight::Regular));
            pen.fit(sides * 2.0 + pen.w(&lines.title, small * 1.15, Weight::Bold) + pad * 1.2, f.w);
            column(scope, &[pen.lay(&lines.time, small, Weight::Regular, ink)], x0, x1, below_mid, 0.0, Align::Start, None);
            column(scope, &[pen.lay(&lines.title, small * 1.15, Weight::Bold, ink)], x0, x1, below_mid, 0.0, Align::Center, None);
            column(scope, &[pen.lay(&lines.exposure, small, Weight::Regular, ink)], x0, x1, below_mid, 0.0, Align::End, None);
        }
        Layout::Over => {
            let second = [lines.time.as_str(), lines.place.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("  ");
            let need = pen.w(&lines.title, big, Weight::Bold).max(pen.w(&lines.exposure, small, Weight::Regular)).max(pen.w(&second, small, Weight::Regular));
            pen.fit(need, f.w - pad * 2.0);
            let shadow = Some(named_args!(Shadow(color = fade(Color::Black, 0.55 * alpha), offset = Offset::new(0.0, u * 0.002), blur_radius = u * 0.008)));
            let rows = [
                pen.lay(&lines.title, big, Weight::Bold, fade(ink, alpha)),
                pen.lay(&lines.exposure, small, Weight::Regular, fade(sub, alpha)),
                pen.lay(&[lines.time.as_str(), lines.place.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("  "), small, Weight::Regular, fade(sub, alpha)),
            ];
            let total: f32 = rows.iter().filter(|r| r.size.width > 0).map(height).sum::<f32>() + small * 0.3 * 2.0;
            let cy = match s.place {
                Place::Top => pad + total / 2.0,
                Place::Middle => f.h / 2.0,
                Place::Bottom => f.h - pad - total / 2.0,
            };
            column(scope, &rows, pad, f.w - pad, cy, small * 0.3, s.align, shadow);
        }
        Layout::Plate => {
            let ph_ = 0.13 * u * k;
            let py = match s.place {
                Place::Top => 0.0,
                Place::Middle => (f.h - ph_) / 2.0,
                Place::Bottom => f.h - ph_,
            };
            let plate = match bg {
                Bg::Solid(c) => fade(c, alpha),
                _ => fade(Color::Black, 0.6 * alpha),
            };
            named_args!(scope.draw_rect(plate, top_left = Offset::new(0.0, py), size = Size::new(f.w, ph_)));
            let mid = py + ph_ / 2.0;
            let lw = pen.w(&lines.title, big * 0.9, Weight::Bold).max(pen.w(&lines.time, small * 0.9, Weight::Regular));
            let rw = pen.w(&lines.exposure, small, Weight::Medium).max(pen.w(&lines.place, small * 0.9, Weight::Regular));
            pen.fit(lw + rw + pad, f.w - pad * 2.0);
            let left = [pen.lay(&lines.title, big * 0.9, Weight::Bold, ink), pen.lay(&lines.time, small * 0.9, Weight::Regular, sub)];
            column(scope, &left, pad, f.w - pad, mid, small * 0.3, Align::Start, None);
            let right = [pen.lay(&lines.exposure, small, Weight::Medium, ink), pen.lay(&lines.place, small * 0.9, Weight::Regular, sub)];
            column(scope, &right, pad, f.w - pad, mid, small * 0.3, Align::End, None);
        }
        Layout::Stamp => {
            let date = if lines.time.is_empty() { String::new() } else { lines.time.clone() };
            let glow = Some(named_args!(Shadow(color = fade(Color::from_argb(0xFFFF5A00), 0.8 * alpha), blur_radius = u * 0.012)));
            let t = pen.lay_in(Face::Mono, &date, big * 1.1, Weight::Bold, fade(ink, alpha), 0.08, false);
            put(scope, &t, f.w - pad - width(&t), f.h - pad - height(&t), glow);
        }
        Layout::Instant => {
            let caption = if lines.signature.is_empty() { lines.place.clone() } else { lines.signature.clone() };
            let caption = if caption.is_empty() { lines.title.clone() } else { caption };
            let rows = [
                pen.lay_in(Face::Serif, &caption, big * 1.25, Weight::Regular, ink, 0.0, true),
                pen.lay(&[lines.time.as_str(), lines.exposure.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("   ·   "), small * 0.9, Weight::Regular, sub),
            ];
            column(scope, &rows, f.x, f.x + f.w, below_mid, small * 0.5, s.align, None);
        }
        Layout::Postcard => {
            let name = if lines.place.is_empty() { lines.title.clone() } else { lines.place.clone() };
            let sw0 = (f.height - below_top) * 0.62;
            pen.fit(width(&pen.lay_in(Face::Serif, &name, big * 1.7, Weight::Bold, ink, 0.02, false)), f.w - sw0 - pad);
            let big_name = pen.lay_in(Face::Serif, &name, big * 1.7, Weight::Bold, ink, 0.02, false);
            column(scope, &[big_name], f.x, f.x + f.w * 0.75, below_mid - small * 0.6, 0.0, Align::Start, None);
            let second = [lines.title.as_str(), lines.exposure.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("   ");
            column(scope, &[pen.lay(&second, small * 0.9, Weight::Regular, sub)], f.x, f.x + f.w * 0.75, below_mid + big * 0.9, 0.0, Align::Start, None);
            // the stamp: a toothed square with the date
            let sw = (f.height - below_top) * 0.62;
            let (sx, sy) = (f.x + f.w - sw, below_mid - sw / 2.0);
            named_args!(scope.draw_rect(accent, top_left = Offset::new(sx, sy), size = Size::new(sw, sw)));
            let teeth = 9;
            let tr = sw / teeth as f32 / 2.0 * 0.55;
            for i in 0..teeth {
                let t = (i as f32 + 0.5) / teeth as f32;
                for c in [
                    Offset::new(sx + sw * t, sy),
                    Offset::new(sx + sw * t, sy + sw),
                    Offset::new(sx, sy + sw * t),
                    Offset::new(sx + sw, sy + sw * t),
                ] {
                    let background = match bg {
                        Bg::Solid(c) => c,
                        Bg::Vertical(_, b) | Bg::Diagonal(_, b) => b,
                        Bg::Blur(_) => WHITE,
                    };
                    named_args!(scope.draw_circle(background, radius = tr, center = c));
                }
            }
            named_args!(scope.draw_rect(fade(WHITE, 0.9), top_left = Offset::new(sx + sw * 0.12, sy + sw * 0.12), size = Size::new(sw * 0.76, sw * 0.76)));
            let date = pen.lay_in(Face::Condensed, lines.time.split(' ').next().unwrap_or(""), sw * 0.12, Weight::Bold, accent, 0.0, false);
            put(scope, &date, sx + (sw - width(&date)) / 2.0, sy + (sw - height(&date)) / 2.0, None);
        }
        Layout::Minimal => {
            let line_w = f.w * 0.08;
            named_args!(scope.draw_rect(accent, top_left = Offset::new(f.x + (f.w - line_w) / 2.0, below_top + (f.height - below_top) * 0.28), size = Size::new(line_w, (u * 0.002).max(1.0))));
            let text = [lines.title.as_str(), lines.exposure.as_str(), lines.time.as_str(), lines.place.as_str()]
                .iter()
                .filter(|t| !t.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("  ·  ")
                .to_uppercase();
            pen.fit(width(&pen.lay_in(face, &text, small * 0.8, Weight::Regular, sub, 0.18, false)), f.w);
            let t = pen.lay_in(face, &text, small * 0.8, Weight::Regular, sub, 0.18, false);
            column(scope, &[t], f.x, f.x + f.w, below_top + (f.height - below_top) * 0.6, 0.0, s.align, None);
        }
    }
}

/// The whole picture's frame: the watermark's, or the photo's own.
pub fn frame_of(wm: Option<&Watermark>, pw: f32, ph: f32) -> Frame {
    match wm.and_then(|w| super::designs::design(w.design).map(|d| (d, w))) {
        Some((d, w)) => frame(&d, &w.settings, pw, ph),
        None => Frame { width: pw, height: ph, x: 0.0, y: 0.0, w: pw, h: ph },
    }
}

/// The photo with its layers and its watermark (either may be none), in the frame's px.
#[allow(clippy::too_many_arguments)]
pub fn picture(
    scope: &mut DrawScope,
    measurer: &TextMeasurer,
    fonts: &Fonts,
    scene: &Scene,
    lines: &Lines,
    wm: Option<&Watermark>,
    layers: &[sergi_edit::layers::Layer],
    strokes: &[sergi_edit::markup::Stroke],
    images: &dyn Fn(&str) -> Option<ImageBitmap>,
) {
    let look = crate::layers::draw::Look { measurer, fonts, images };
    let mut on_photo = |s: &mut DrawScope, f: &Frame| {
        crate::layers::draw::draw_layers(s, &look, layers, f.x, f.y, f.w, f.h);
        crate::markup::draw_strokes(s, scene, strokes, f.x, f.y, f.w, f.h);
    };
    match wm {
        Some(wm) if super::designs::design(wm.design).is_some() => draw(scope, measurer, fonts, scene, lines, wm, &mut on_photo),
        _ => {
            let (pw, ph) = scene.size();
            named_args!(scope.draw_image_rect(&scene.photo, dst_size = IntSize::new(pw.round() as i32, ph.round() as i32)));
            on_photo(scope, &Frame { width: pw, height: ph, x: 0.0, y: 0.0, w: pw, h: ph });
        }
    }
}

/// How a frame fits a space `size`: its scale and offset (centred).
pub fn fit(f: &Frame, size: Size) -> (f32, f32, f32) {
    let k = (size.width / f.width).min(size.height / f.height);
    (k, (size.width - f.width * k) / 2.0, (size.height - f.height * k) / 2.0)
}

/// [`picture`] fitted into the scope (scaled down, centred): for the preview and the strip's samples.
#[allow(clippy::too_many_arguments)]
pub fn picture_fitted(
    scope: &mut DrawScope,
    measurer: &TextMeasurer,
    fonts: &Fonts,
    scene: &Scene,
    lines: &Lines,
    wm: Option<&Watermark>,
    layers: &[sergi_edit::layers::Layer],
    strokes: &[sergi_edit::markup::Stroke],
    images: &dyn Fn(&str) -> Option<ImageBitmap>,
) {
    let (pw, ph) = scene.size();
    let f = frame_of(wm, pw, ph);
    let (k, dx, dy) = fit(&f, scope.size());
    scope.translate_with(dx, dy, |s| s.scale_with(k, k, Offset::Zero, |s| picture(s, measurer, fonts, scene, lines, wm, layers, strokes, images)));
}

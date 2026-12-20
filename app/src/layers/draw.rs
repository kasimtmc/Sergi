//! Drawing layers with KompozR over a picture drawn at (`x`, `y`, `w`, `h`): each turned about its centre, a photo
//! in a layer of its own mixed by its blend mode (its edges faded by a mask), shapes, emoji and texts.

use super::shapes;
use crate::watermark::Fonts;
use sergi_edit::layers::{Blend, Content, Layer, TextFace};
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;

/// What drawing layers needs: letters, and the pictures of photo and cut-out layers (none while they load).
pub struct Look<'a> {
    pub measurer: &'a TextMeasurer,
    pub fonts: &'a Fonts,
    pub images: &'a dyn Fn(&str) -> Option<ImageBitmap>,
}

fn argb(c: u32) -> Color {
    Color::from_argb(c)
}

fn blend_mode(b: Blend) -> BlendMode {
    match b {
        Blend::Normal => BlendMode::SrcOver,
        Blend::Multiply => BlendMode::Multiply,
        Blend::Screen => BlendMode::Screen,
        Blend::Overlay => BlendMode::Overlay,
        Blend::SoftLight => BlendMode::Softlight,
        Blend::Lighten => BlendMode::Lighten,
        Blend::Darken => BlendMode::Darken,
        Blend::Difference => BlendMode::Difference,
    }
}

/// A text laid out at `px` (in its letters, its colour), one line.
/// A text layer's typeface: its downloaded font if it has one, else the face's bundled one.
pub fn family(look: &Look, face: TextFace, font: Option<&str>) -> FontFamily {
    font.and_then(|n| crate::gfonts::font_family(n, true)).unwrap_or_else(|| match face {
        TextFace::Sans => look.fonts.sans.clone(),
        TextFace::Condensed => look.fonts.condensed.clone(),
        TextFace::Serif => look.fonts.serif.clone(),
        TextFace::Mono => look.fonts.mono.clone(),
    })
}

/// The size in pixels a text layer `lw` wide is written at (the text and its plate's margin fill the width).
pub fn text_px(look: &Look, layer: &Layer, lw: f32) -> Option<f32> {
    let Content::Text { text, face, font, plate, bold, .. } = &layer.content else { return None };
    let pad = if plate.is_some() { 0.5 } else { 0.0 };
    let r0 = lay(look, text, *face, font.as_deref(), *bold, Color::Black, REF);
    Some(REF * lw / (r0.size.width.max(1) as f32 + REF * pad))
}

fn lay(look: &Look, text: &str, face: TextFace, font: Option<&str>, bold: bool, color: Color, px: f32) -> TextLayoutResult {
    let family = family(look, face, font);
    let style = TextStyle {
        color,
        font_size: px.sp(),
        font_weight: Some(if bold { FontWeight::Bold } else { FontWeight::Normal }),
        font_family: Some(family),
        ..TextStyle::Default
    };
    look.measurer.measure_with(
        text.to_string(),
        style,
        TextOverflow::Clip,
        false,
        1,
        Vec::new(),
        Constraints::default(),
        LayoutDirection::Ltr,
        Density { density: 1.0, font_scale: 1.0 },
        look.measurer.default_font_family_resolver().clone(),
        false,
    )
}

/// An emoji laid out at `px` (the system's letters).
fn lay_emoji(look: &Look, emoji: &str, px: f32) -> TextLayoutResult {
    let style = TextStyle { font_size: px.sp(), ..TextStyle::Default };
    look.measurer.measure_with(
        emoji.to_string(),
        style,
        TextOverflow::Visible,
        false,
        1,
        Vec::new(),
        Constraints::default(),
        LayoutDirection::Ltr,
        Density { density: 1.0, font_scale: 1.0 },
        look.measurer.default_font_family_resolver().clone(),
        false,
    )
}

/// The reference size texts are measured at, to be scaled to their width.
const REF: f32 = 100.0;

/// A layer's height for its width `lw` (its picture's, shape's or text's own proportions); none while its picture
/// loads.
pub fn height(look: &Look, layer: &Layer, lw: f32) -> Option<f32> {
    Some(match &layer.content {
        Content::Photo { path, .. } | Content::Cutout { path } => {
            let b = (look.images)(path)?;
            lw * b.height() as f32 / b.width().max(1) as f32
        }
        Content::Shape { .. } => lw,
        Content::Emoji(e) => {
            let r = lay_emoji(look, e, REF);
            lw * r.size.height as f32 / (r.size.width.max(1)) as f32
        }
        Content::Text { text, face, font, bold, plate, .. } => {
            let r = lay(look, text, *face, font.as_deref(), *bold, Color::Black, REF);
            let pad = if plate.is_some() { 0.5 } else { 0.0 };
            let (tw, th) = (r.size.width.max(1) as f32 + REF * pad, r.size.height as f32 + REF * pad * 0.6);
            lw * th / tw
        }
    })
}

/// Draws `layers` over the picture at (`x`, `y`, `w`, `h`).
pub fn draw_layers(scope: &mut DrawScope, look: &Look, layers: &[Layer], x: f32, y: f32, w: f32, h: f32) {
    // (what is laid over the picture stays on it)
    scope.clip_rect_with(x, y, x + w, y + h, kompoz::ui::graphics_context::ClipOp::Intersect, |s| {
        for layer in layers {
            draw_layer(s, look, layer, x, y, w, h);
        }
    });
}

fn draw_layer(scope: &mut DrawScope, look: &Look, layer: &Layer, x: f32, y: f32, w: f32, h: f32) {
    let lw = layer.width * w;
    let Some(lh) = height(look, layer, lw) else { return };
    let (cx, cy) = (x + layer.x * w, y + layer.y * h);
    let r = Rect { left: cx - lw / 2.0, top: cy - lh / 2.0, right: cx + lw / 2.0, bottom: cy + lh / 2.0 };
    let alpha = layer.opacity.clamp(0.0, 1.0);
    let feathered = matches!(layer.content, Content::Photo { feather, .. } if feather > 0.0);
    scope.rotate_with(layer.turn, Offset::new(cx, cy), |s| {
        if layer.edge {
            edge(s, look, &layer.content, r, alpha);
        }
        if layer.blend == Blend::Normal && !feathered {
            content(s, look, &layer.content, r, alpha);
            return;
        }
        // in a layer of its own: mixed by its blend mode (at its opacity), its mask fading it first
        let mut paint = Paint();
        paint.blend_mode = blend_mode(layer.blend);
        paint.color = Color::new(0.0, 0.0, 0.0, alpha);
        let size = s.size();
        let (density, direction) = (Density { density: 1.0, font_scale: 1.0 }, LayoutDirection::Ltr);
        s.draw_into_canvas(|c| {
            c.with_save_layer(r, &paint, |c| {
                let mut s = DrawScope::over_canvas(c, size, direction, density);
                content(&mut s, look, &layer.content, r, 1.0);
            });
        });
    });
}

/// A sticker's die-cut edge under its content in `r`: its outline grown by a share of its size, in white, over a
/// light shadow a little below (a picture's by its see-through parts, a shape's by its path).
fn edge(s: &mut DrawScope, look: &Look, content: &Content, r: Rect, alpha: f32) {
    let (lw, lh) = (r.right - r.left, r.bottom - r.top);
    let grow = lw.max(lh) * 0.05;
    let shadow = Color::new(0.0, 0.0, 0.0, 0.22);
    match content {
        Content::Cutout { path } | Content::Photo { path, .. } => {
            let Some(b) = (look.images)(path) else { return };
            // the silhouette, tinted, laid round on three rings (thin parts are grown evenly too)
            let silhouette = |s: &mut DrawScope, color: Color, dx: f32, dy: f32| {
                for ring in [1.0, 0.66, 0.33] {
                    for k in 0..24 {
                        let a = k as f32 * std::f32::consts::TAU / 24.0;
                        let (ox, oy) = (dx + grow * ring * a.cos(), dy + grow * ring * a.sin());
                        named_args!(s.draw_image_rect(
                            &b,
                            dst_offset = IntOffset::new((r.left + ox).round() as i32, (r.top + oy).round() as i32),
                            dst_size = IntSize::new(lw.round() as i32, lh.round() as i32),
                            alpha = alpha,
                            color_filter = Some(ColorFilter::tint(color, BlendMode::SrcIn)),
                        ));
                    }
                }
            };
            silhouette(s, shadow, 0.0, grow * 0.5);
            silhouette(s, Color::White, 0.0, 0.0);
        }
        Content::Shape { shape, .. } => {
            let path = shapes::path(*shape);
            // (the path is in a unit square: its stroke is scaled with it)
            let width = 2.0 * grow / lw.max(1.0);
            for (color, dy) in [(shadow, grow * 0.5), (Color::White, 0.0)] {
                s.translate_with(r.left, r.top + dy, |s| {
                    s.scale_with(lw, lh, Offset::Zero, |s| {
                        named_args!(s.draw_path(&path, color, alpha = alpha, style = Stroke::new(width, 0.0, StrokeCap::Round, StrokeJoin::Round, None).into()));
                        named_args!(s.draw_path(&path, color, alpha = alpha));
                    });
                });
            }
        }
        _ => {}
    }
}

/// A layer's content drawn in `r` (not turned: its scope is), at `alpha`.
fn content(s: &mut DrawScope, look: &Look, content: &Content, r: Rect, alpha: f32) {
    let (left, top, lw, lh) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    let image = |s: &mut DrawScope, b: &ImageBitmap| {
        named_args!(s.draw_image_rect(
            b,
            dst_offset = IntOffset::new(left.round() as i32, top.round() as i32),
            dst_size = IntSize::new(lw.round() as i32, lh.round() as i32),
            alpha = alpha,
        ));
    };
    match content {
        Content::Photo { path, feather } => {
            let Some(b) = (look.images)(path) else { return };
            image(s, &b);
            if *feather > 0.0 {
                // its edges faded: what lies past the mask's middle goes
                let feather = feather.clamp(0.0, 1.0);
                let center = Offset::new(left + lw / 2.0, top + lh / 2.0);
                let radius = (lw * lw + lh * lh).sqrt() / 2.0;
                let (solid, clear) = (Color::Black, Color::new(0.0, 0.0, 0.0, 0.0));
                let brush = Brush::radial_gradient_stops(&[(0.0, solid), (1.0 - feather * 0.95, solid), (1.0, clear)], center, radius * (1.0 - feather * 0.45), TileMode::Clamp);
                named_args!(s.draw_rect(brush, top_left = Offset::new(left, top), size = Size::new(lw, lh), blend_mode = BlendMode::DstIn));
            }
        }
        Content::Cutout { path } => {
            if let Some(b) = (look.images)(path) {
                image(s, &b);
            }
        }
        Content::Shape { shape, color } => {
            let path = shapes::path(*shape);
            let color = argb(*color);
            s.translate_with(left, top, |s| {
                s.scale_with(lw, lh, Offset::Zero, |s| named_args!(s.draw_path(&path, color, alpha = alpha)));
            });
        }
        Content::Emoji(e) => {
            let r0 = lay_emoji(look, e, REF);
            let px = REF * lw / r0.size.width.max(1) as f32;
            let r = lay_emoji(look, e, px);
            s.draw_text_with(&r, Color::Unspecified, Offset::new(left, top), alpha, None, None, None, BlendMode::SrcOver);
        }
        Content::Text { text, face, font, color, plate, bold } => {
            let pad = if plate.is_some() { 0.5 } else { 0.0 };
            let r0 = lay(look, text, *face, font.as_deref(), *bold, Color::Black, REF);
            let k = lw / (r0.size.width.max(1) as f32 + REF * pad);
            let px = REF * k;
            if let Some(p) = plate {
                named_args!(s.draw_round_rect(
                    argb(*p),
                    top_left = Offset::new(left, top),
                    size = Size::new(lw, lh),
                    corner_radius = CornerRadius::new(px * 0.3, px * 0.3),
                    alpha = alpha,
                ));
            }
            let r = lay(look, text, *face, font.as_deref(), *bold, argb(*color), px);
            let (tx, ty) = (left + (lw - r.size.width as f32) / 2.0, top + (lh - r.size.height as f32) / 2.0);
            s.draw_text_with(&r, Color::Unspecified, Offset::new(tx, ty), alpha, None, None, None, BlendMode::SrcOver);
        }
    }
}

/// The topmost layer under the point (`px`, `py`) of the picture at (`x`, `y`, `w`, `h`), if any.
#[allow(clippy::too_many_arguments)]
pub fn hit(look: &Look, layers: &[Layer], x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> Option<usize> {
    layers.iter().enumerate().rev().find_map(|(i, l)| {
        let lw = l.width * w;
        let lh = height(look, l, lw)?;
        let (cx, cy) = (x + l.x * w, y + l.y * h);
        // the point turned back by the layer's turn, about its centre
        let (s, c) = (-l.turn).to_radians().sin_cos();
        let (dx, dy) = (px - cx, py - cy);
        let (rx, ry) = (dx * c - dy * s, dx * s + dy * c);
        (rx.abs() <= lw / 2.0 && ry.abs() <= lh / 2.0).then_some(i)
    })
}

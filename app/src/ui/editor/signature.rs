//! A signature: written on a pad with a finger, kept as a see-through picture, laid over the photo as a layer (so it can
//! be moved, scaled and turned); the ones made before are there to use again.

use super::tiles::ACCENT;
use crate::Res;
use sergi_edit::markup::{Pen, Shape, Stroke};
use kompoz::prelude::*;
use kompoz::ui::draw::{Canvas as DrawCanvas, DrawScope};
use kompoz::ui::input::{PointerEventType, PointerInputScope};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

const COLORS: [u32; 4] = [0xFF111111, 0xFFFFFFFF, 0xFF1F4FD8, 0xFFD7263D];
/// A line's width, a fraction of the pad's height.
const WIDTH: f32 = 0.022;
/// The pad's shape, and how wide it is kept.
const RATIO: f32 = 1.6;
const KEPT: i32 = 1600;

fn dir() -> PathBuf {
    crate::platform::bridge().data_dir().join("signatures")
}

/// The signatures kept, the newest first.
fn saved() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().to_string_lossy().to_string())
        .filter(|p| p.ends_with(".png"))
        .collect();
    v.sort_by(|a, b| b.cmp(a));
    v
}

/// The strokes as a picture of their own, kept; its file.
fn keep(strokes: &[Stroke]) -> Option<String> {
    let (w, h) = (KEPT, (KEPT as f32 / RATIO) as i32);
    let bitmap = ImageBitmap::try_new(w, h, ImageBitmapConfig::Argb8888, true, &kompoz::graphics::colorspace::ColorSpaces::Srgb)?;
    {
        let mut canvas = DrawCanvas::from_image(&bitmap);
        let mut scope = DrawScope::over_canvas(&mut canvas, Size::new(w as f32, h as f32), LayoutDirection::Ltr, Density { density: 1.0, font_scale: 1.0 });
        crate::markup::draw_lines(&mut scope, strokes, w as f32, h as f32);
    }
    let img = ::image::RgbaImage::from_raw(w as u32, h as u32, bitmap.pixels().as_ref().clone())?;
    let img = super::layers::trimmed(&img)?;
    let _ = std::fs::create_dir_all(dir());
    let file = dir().join(format!("{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()));
    img.save(&file).ok()?;
    Some(file.to_string_lossy().to_string())
}

/// A copy of the signature at `path` for this edit: deleting the kept one doesn't take it off the photo.
fn lent(path: &str) -> Option<String> {
    let dir = crate::platform::bridge().cache_dir().join("edit");
    let _ = std::fs::create_dir_all(&dir);
    let copy = dir.join(format!("sign-{}", std::path::Path::new(path).file_name()?.to_string_lossy()));
    std::fs::copy(path, &copy).ok()?;
    Some(copy.to_string_lossy().to_string())
}

#[kompozable]
pub fn SignaturePage(on_pick: Rc<dyn Fn(String)>) {
    let strokes = remember(|| mutable_state_of(Vec::<Stroke>::new()));
    let color = remember(|| mutable_state_of(COLORS[0]));
    let kept = remember(|| mutable_state_of(saved()));
    let ink = strokes.clone();
    let gesture = move |scope: PointerInputScope| {
        let ink = ink.clone();
        async move {
            scope
                .await_each_gesture(move |s| {
                    let ink = ink.clone();
                    async move {
                        let down = s.await_pointer_event().await;
                        if down.r#type != PointerEventType::Press {
                            return;
                        }
                        let Some(first) = down.changes.first() else { return };
                        first.consume();
                        let size = s.size();
                        let at = |p: Offset| (p.x / size.width.max(1) as f32, p.y / size.height.max(1) as f32);
                        let before = ink.get();
                        let mut line = Stroke::new(Pen::Pen, Shape::Free, 0, WIDTH, 1.0, at(first.position));
                        loop {
                            let mut now = before.clone();
                            now.push(line.clone());
                            ink.set(now);
                            let e = s.await_pointer_event().await;
                            let Some(c) = e.changes.first() else { break };
                            match e.r#type {
                                PointerEventType::Move => {
                                    c.consume();
                                    line.to(at(c.position));
                                }
                                PointerEventType::Release => break,
                                _ if !c.pressed => break,
                                _ => {}
                            }
                        }
                    }
                })
                .await;
        }
    };
    Column(
        modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::navigation_bars()).padding(16.dp()),
        vertical_arrangement = Arrangement::spaced_by(16.dp()),
        content = move || {
            // (the colour chosen is every line's)
            let inked = |argb: u32, lines: Vec<Stroke>| lines.into_iter().map(|l| Stroke { color: argb, ..l }).collect::<Vec<_>>();
            let lines = inked(color.get(), strokes.get());
            let empty = lines.is_empty();
            let paper = if color.get() == COLORS[1] { Color::from_argb(0xFF3A3F3B) } else { Color::White };
            let (drawn, gesture) = (lines.clone(), gesture.clone());
            Box(
                modifier = Modifier.fill_max_width().aspect_ratio(RATIO).clip(RoundedCornerShape(16.dp())).background(paper),
                content_alignment = Alignment::Center,
                content = move || {
                    if empty {
                        Text(string_resource(Res::string::signature_hint()), color = Color::from_argb(0xFF8E8E93));
                    }
                    let drawn = drawn.clone();
                    Canvas(
                        modifier = Modifier.fill_max_size().pointer_input((), gesture.clone()),
                        on_draw = move |s: &mut DrawScope| {
                            let (w, h) = (s.size().width, s.size().height);
                            crate::markup::draw_lines(s, &drawn, w, h)
                        },
                    );
                },
            );
            let (color, strokes, pick) = (color.clone(), strokes.clone(), on_pick.clone());
            Row(
                modifier = Modifier.fill_max_width(),
                horizontal_arrangement = Arrangement::spaced_by(10.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    for argb in COLORS {
                        let (c, on) = (color.clone(), color.get() == argb);
                        Box(
                            modifier = Modifier
                                .size(32.dp())
                                .clip(CircleShape)
                                .background(Color::from_argb(argb))
                                .border(if on { 3.dp() } else { 1.dp() }, if on { ACCENT } else { Color::White.copy(alpha = 0.3) }, Arc::new(CircleShape))
                                .clickable(on_click = move || c.set(argb)),
                        );
                    }
                    Spacer(modifier = Modifier.weight(1.0));
                    let ink = strokes.clone();
                    TextButton(
                        on_click = move || ink.set(Vec::new()),
                        enabled = !empty,
                        content = || Text(string_resource(Res::string::signature_clear())),
                    );
                    let (lines, pick) = (lines.clone(), pick.clone());
                    Button(
                        on_click = move || {
                            if let Some(path) = keep(&lines).and_then(|p| lent(&p)) {
                                pick(path);
                            }
                        },
                        enabled = !empty,
                        content = || Text(string_resource(Res::string::done())),
                    );
                },
            );
            if !kept.get().is_empty() {
                Text(string_resource(Res::string::signature_saved()), color = Color::White);
                let (kept, pick) = (kept.clone(), on_pick.clone());
                LazyColumn(
                    modifier = Modifier.fill_max_width().weight(1.0),
                    vertical_arrangement = Arrangement::spaced_by(8.dp()),
                    content = move |list: &mut LazyListScope| {
                        for path in kept.get() {
                            let (kept, pick) = (kept.clone(), pick.clone());
                            list.item(content = move || Saved(path.clone(), kept.clone(), pick.clone()));
                        }
                    },
                );
            }
        },
    );
}

/// A kept signature: a tap uses it, the bin deletes it.
#[kompozable]
fn Saved(path: String, kept: MutableState<Vec<String>>, on_pick: Rc<dyn Fn(String)>) {
    let _ = crate::layers::version();
    let picture = crate::layers::bitmap(&path, 800);
    let used = path.clone();
    Row(
        modifier = Modifier
            .fill_max_width()
            .height(80.dp())
            .clip(RoundedCornerShape(12.dp()))
            .background(Color::from_argb(0xFF9DA29E))
            .clickable(on_click = move || {
                if let Some(path) = lent(&used) {
                    on_pick(path);
                }
            })
            .padding(8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let picture = picture.clone();
            Box(
                modifier = Modifier.weight(1.0).fill_max_height(),
                content = move || {
                    if let Some(b) = picture.clone() {
                        BitmapImage(b, Some(string_resource(Res::string::signature())), modifier = Modifier.fill_max_size(), content_scale = ContentScale::Fit);
                    }
                },
            );
            let (path, kept) = (path.clone(), kept.clone());
            IconButton(
                on_click = move || {
                    let _ = std::fs::remove_file(&path);
                    kept.set(saved());
                },
                content = || crate::ui::tip::TipIcon(crate::ui::icons::Delete(), Some(string_resource(Res::string::signature_delete())), tint = Color::Black),
            );
        },
    );
}

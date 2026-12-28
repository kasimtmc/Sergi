//! The photo editor: crop, adjust, filters on a preview made by sergi-edit (the same code that saves, from a
//! smaller copy of the photo); undo, redo, a look at the original; save as a copy or over the original.

pub(crate) mod adjust;
mod ai;
mod beauty;
pub(crate) mod crop;
pub(crate) mod filters;
mod font_picker;
mod grade;
pub(crate) mod layers;
mod markup;
pub(crate) mod save;
mod signature;
mod sticker_page;
mod watermark;
pub mod tiles;

use crate::Res;
use crate::platform::{self, bridge};
use crate::settings::SaveAs;
use crate::player::engine::Zoom;
use kompoz::ui::input::{PointerEventPass, PointerInputScope};
use sergi_edit::{EditStack, History, export_image, load_oriented, render};
use sergi_index::MediaItem;
use ::image::RgbaImage;
use kompoz::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// The preview's source: the photo no bigger than this on its longer side.
const PREVIEW_SIDE: u32 = 1600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Crop,
    Adjust,
    Filters,
    Beauty,
    Layers,
    Markup,
    Watermark,
    Ai,
}

/// The pictures an edit can start from (`EditStack::base`): the photo (0), then what AI tools made of it; each full
/// size (what is saved) and small (the preview's source).
#[derive(Clone, Default)]
pub struct Bases {
    pub full: Vec<Arc<RgbaImage>>,
    pub previews: Vec<Arc<RgbaImage>>,
}

impl PartialEq for Bases {
    fn eq(&self, o: &Bases) -> bool {
        self.full.len() == o.full.len() && self.full.iter().zip(&o.full).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

impl Bases {
    pub fn preview(&self, base: u32) -> Option<Arc<RgbaImage>> {
        self.previews.get(base as usize).or(self.previews.last()).cloned()
    }

    pub fn full(&self, base: u32) -> Option<Arc<RgbaImage>> {
        self.full.get(base as usize).or(self.full.last()).cloned()
    }

    /// A new base made of `img` (full size); its index.
    pub fn push(&mut self, img: RgbaImage) -> u32 {
        let preview = render(&img, &EditStack::default(), Some(PREVIEW_SIDE));
        self.full.push(Arc::new(img));
        self.previews.push(Arc::new(preview));
        (self.full.len() - 1) as u32
    }
}

/// A picture as a key: the very same one (kept by the key, so that no other comes to be where it was in memory).
#[derive(Clone)]
struct Same(Arc<RgbaImage>);

impl PartialEq for Same {
    fn eq(&self, o: &Same) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Saving {
    No,
    Busy,
    Failed,
}

/// The name of a saved copy: `IMG_1.jpg` → `IMG_1_edited.jpg` (`.png` for a cut-out).
fn copy_name(path: &str, png: bool) -> String {
    let file = path.rsplit('/').next().unwrap_or("photo");
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    format!("{stem}_edited.{}", if png { "png" } else { "jpg" })
}

fn temp_file(png: bool) -> PathBuf {
    let dir = bridge().cache_dir().join("edit");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(if png { "edited.png" } else { "edited.jpg" })
}

#[kompozable]
pub fn Editor(item: MediaItem, items: Arc<[MediaItem]>, on_close: Rc<dyn Fn()>) {
    let bases = remember_keyed(item.id, || mutable_state_of(Bases::default()));
    let path = item.path.clone();
    LaunchedEffect(item.id, async {
        let p = path.clone();
        let loaded = with_context_background(Dispatchers::IO, move || async move {
            load_oriented(std::path::Path::new(&p)).ok().map(|img| {
                let mut b = Bases::default();
                b.push(img);
                b
            })
        })
        .await;
        if let Some(b) = loaded {
            bases.set(b);
        }
    });
    let history = remember_keyed(item.id, || mutable_state_of(History::new()));
    let ai = remember_keyed(item.id, || mutable_state_of(ai::AiState::default()));
    let tab = remember(|| mutable_state_of(Tab::Adjust));
    let comparing = remember(|| mutable_state_of(false));
    // the picture's zoom (two fingers; one is the tools'), and the area it is in
    let zoom = remember(|| mutable_state_of(Zoom::FITTED));
    let area_size = remember(|| mutable_state_of((0.0f32, 0.0f32)));
    let pinch = {
        let (zoom, area) = (zoom.clone(), area_size.clone());
        move |s: PointerInputScope| {
            let (zoom, area) = (zoom.clone(), area.clone());
            async move {
                s.await_pointer_event_scope(move |s| async move {
                    loop {
                        let e = s.await_pointer_event_with(PointerEventPass::Initial).await;
                        if e.changes.iter().filter(|c| c.pressed && c.previous_pressed).count() < 2 {
                            continue;
                        }
                        let (from, pan, window) = (e.calculate_centroid(false), e.calculate_pan(), area.get());
                        let from = (from.x - window.0 / 2.0, from.y - window.1 / 2.0);
                        let to = zoom.get().pinched(from, (pan.x, pan.y), e.calculate_zoom(), window, window);
                        if to != zoom.get() {
                            zoom.set(to);
                        }
                        e.changes.iter().for_each(|c| c.consume());
                    }
                })
                .await
            }
        }
    };
    let asking_discard = remember(|| mutable_state_of(false));
    let saving = remember(|| mutable_state_of(Saving::No));
    let wm_ctx = watermark::remember_ctx(item.clone());
    let wm_editing = remember(|| mutable_state_of(false));
    let crop_ui = crop::remember_crop_ui();
    let layer_ui = layers::remember_layer_ui();
    let markup_ui = markup::remember_markup_ui();
    let beauty_ui = beauty::remember_beauty_ui();
    let page_scope = remember_coroutine_scope();
    // What the preview shows: the crop tab shows the whole (turned) picture with the crop's frame over it.
    let shown = {
        let mut s = history.get().shown().clone();
        if tab.get() == Tab::Crop {
            s.crop = None;
            s.watermark = None;
            s.layers.clear();
            s.strokes.clear();
        }
        if tab.get() == Tab::Beauty {
            // (the picture the edit starts from, its colour on it: touches land where they look)
            s = EditStack { base: s.base, beauty: s.beauty.clone(), adjust: s.adjust, filter: s.filter, filter_strength: s.filter_strength, ..EditStack::default() };
        }
        if tab.get() == Tab::Ai {
            // (the AI tools work on the base itself: no crop, turn or color over it, taps land where they look)
            s = EditStack { base: s.base, ..EditStack::default() };
        }
        s
    };
    let source = bases.get().preview(shown.base);
    let rendered = remember(|| mutable_state_of(None::<Arc<RgbaImage>>));
    // pulling the photo's corners: all of it shown with room round it (`rendered_whole`: what is shown is that)
    let whole = tab.get() == Tab::Crop && crop_ui.tool.get() == crop::CropTool::Free;
    let rendered_whole = remember(|| mutable_state_of(false));
    let src_key = source.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize);
    // (what the app draws over the picture isn't rendered)
    let stack = EditStack { layers: Vec::new(), strokes: Vec::new(), watermark: None, ..shown.clone() };
    // One render at a time, then the newest asked for meanwhile: a slider on the move shows as many of its values as
    // there is time for (a render dropped for each new value would never be done).
    let wanted = remember(|| Rc::new(RefCell::new(None::<(Arc<RgbaImage>, EditStack, bool)>)));
    let rendering = remember(|| Rc::new(Cell::new(false)));
    LaunchedEffect((src_key, stack.clone(), whole), async {
        let Some(src) = source.clone() else { return };
        *wanted.borrow_mut() = Some((src, stack.clone(), whole));
        if rendering.replace(true) {
            return;
        }
        let (wanted, rendering, rendered, rendered_whole) = (wanted.clone(), rendering.clone(), rendered.clone(), rendered_whole.clone());
        page_scope.launch(async move {
            loop {
                let next = wanted.borrow_mut().take();
                let Some((src, stack, whole)) = next else { break };
                let t = std::time::Instant::now();
                let out = with_context_background(Dispatchers::IO, move || async move {
                    Arc::new(if whole { sergi_edit::warp::whole(&render(&src, &stack.flat(), None), &stack) } else { sergi_edit::preview(&src, &stack) })
                })
                .await;
                crate::perf::took("an edit's preview", t);
                rendered.set(Some(out));
                rendered_whole.set(whole);
            }
            rendering.set(false);
        });
    });
    let close = on_close.clone();
    let ask = asking_discard.clone();
    let h = history.clone();
    let leave: Rc<dyn Fn()> = Rc::new(move || if h.get().changed() { ask.set(true) } else { close() });
    let leave_back = leave.clone();
    BackHandler(on_back = move || leave_back());
    // An overwrite's answer (the system's confirmation).
    let (done_close, done_saving) = (on_close.clone(), saving.clone());
    DisposableEffect((), || {
        let (c, s) = (done_close.clone(), done_saving.clone());
        platform::set_on_request_result(Some(Box::new(move |code, ok| {
            if code == platform::REQUEST_OVERWRITE {
                if ok {
                    // the loader keeps pictures by their path, which stays: the old one would show
                    kompoz::coil::clear_image_cache();
                    c()
                } else {
                    s.set(Saving::No)
                }
            }
        })));
        on_dispose(|| platform::set_on_request_result(None))
    });
    let scope = remember_coroutine_scope();
    let save: Rc<dyn Fn(bool)> = {
        let (item, history, saving, close, scope, bases, wm_ctx) =
            (item.clone(), history.clone(), saving.clone(), on_close.clone(), scope.clone(), bases.clone(), wm_ctx.clone());
        Rc::new(move |over: bool| {
            let stack = history.get().current().clone();
            let Some(base) = bases.get().full(stack.base) else { return };
            saving.set(Saving::Busy);
            let (item, saving, close) = (item.clone(), saving.clone(), close.clone());
            // a cut-out is saved as PNG (it keeps the see-through parts)
            let png = sergi_edit::has_clear_parts(&base);
            let scope_item = item.clone();
            let wm_ctx = wm_ctx.clone();
            scope.launch(async move {
                let src = PathBuf::from(&scope_item.path);
                let tmp = temp_file(png);
                let quality = crate::settings::get().quality;
                let written = if stack.watermark.is_some() || !stack.layers.is_empty() || !stack.strokes.is_empty() {
                    let (wm, layers, strokes) = (stack.watermark.clone(), stack.layers.clone(), stack.strokes.clone());
                    // the edit rendered aside, the watermark drawn over it here (KompozR draws on this thread), then
                    // written with the photo's EXIF
                    let plain = sergi_edit::EditStack { watermark: None, layers: Vec::new(), strokes: Vec::new(), ..stack.clone() };
                    let read = layers.clone();
                    let rendered = with_context_background(Dispatchers::IO, move || async move {
                        save::read_layers(&read);
                        render(&base, &plain, None)
                    })
                    .await;
                    match save::draw_over(&rendered, wm.as_ref(), &layers, &strokes, &wm_ctx) {
                        Some(bitmap) => with_context_background(Dispatchers::IO, {
                            let (tmp, src) = (tmp.clone(), src.clone());
                            move || async move { save::write(&bitmap, &src, sergi_edit::color_profile(&src), &tmp, quality) }
                        })
                        .await,
                        None => false,
                    }
                } else {
                    with_context_background(Dispatchers::IO, {
                        let tmp = tmp.clone();
                        move || async move { export_image(&base, &src, &stack, &tmp, quality).is_ok() }
                    })
                    .await
                };
                if !written {
                    saving.set(Saving::Failed);
                } else if over && !png {
                    bridge().overwrite(&item, &tmp); // (the answer: set_on_request_result above)
                } else if bridge().save_copy(&item, &tmp, &copy_name(&item.path, png)).is_some() {
                    // (a deleted copy's name is used again: the loader would show that one's picture)
                    kompoz::coil::clear_image_cache();
                    close();
                } else {
                    crate::platform::log("saving: the copy couldn't be added to the library");
                    saving.set(Saving::Failed);
                }
            });
        })
    };
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black),
        content = move || {
            // a watermark's settings: a page of their own over the editor
            if wm_editing.get() {
                watermark::WatermarkSettings(history.clone(), rendered.get().or(source.clone()), wm_ctx.clone(), wm_editing.clone());
                return;
            }
            if layer_ui.page.get() != layers::Page::None && !layers::in_sheet(&layer_ui.page.get()) {
                layers::LayersPage(history.clone(), layer_ui.clone(), items.clone(), wm_ctx.clone(), page_scope.clone());
                return;
            }
            // the sticker, emoji and signature pickers: a sheet over the editor, the picture in sight above it
            if layers::in_sheet(&layer_ui.page.get()) {
                layers::LayersSheet(history.clone(), layer_ui.clone(), items.clone(), page_scope.clone());
            }
            TopBar(history.clone(), leave.clone(), save.clone(), saving.get() == Saving::Busy);
            // a wide window: the picture on the left, the tools in a column on the right
            let wide = sergi_index::wide::is_wide(crate::ui::window_width_dp());
            let area = || {
            Box(
                modifier = (if wide { Modifier.weight(1.0).fill_max_height() } else { Modifier.fill_max_width().weight(1.0) })
                    .clip_to_bounds()
                    .on_size_changed({
                        let s = area_size.clone();
                        move |z: IntSize| s.set((z.width as f32, z.height as f32))
                    })
                    .pointer_input(0u8, pinch.clone()),
                content_alignment = Alignment::Center,
                content = || {
                    let original = bases.get().preview(0);
                    let picture = if comparing.get() { original } else { rendered.get().or(source.clone()) };
                    // the picture and what is drawn over it, zoomed together (two fingers)
                    let z = zoom.get();
                    Box(
                        modifier = Modifier.fill_max_size().graphics_layer(scale_x = z.factor, scale_y = z.factor, translation_x = z.x, translation_y = z.y),
                        content_alignment = Alignment::Center,
                        content = || {
                        let original = bases.get().preview(0);
                        let picture = if comparing.get() { original } else { rendered.get().or(source.clone()) };
                        let over = shown.watermark.is_some() || !shown.layers.is_empty() || !shown.strokes.is_empty();
                        match (picture.clone(), over) {
                            (Some(img), true) if !comparing.get() => {
                                watermark::PicturePreview(img, shown.watermark.clone(), shown.layers.clone(), shown.strokes.clone(), wm_ctx.clone())
                            }
                            (Some(img), _) => Preview(img),
                            _ => IndeterminateCircularProgressIndicator(),
                        }
                        if tab.get() == Tab::Layers
                            && !comparing.get()
                            && let Some(img) = rendered.get().or(source.clone())
                        {
                            layers::LayersOverlay(history.clone(), layer_ui.clone(), (img.width(), img.height()), shown.watermark.clone(), wm_ctx.clone());
                        }
                        if tab.get() == Tab::Beauty
                            && !comparing.get()
                            && beauty_ui.section.get() == beauty::Section::Body
                            && let Some(img) = rendered.get()
                        {
                            beauty::BeautyOverlay(history.clone(), beauty_ui.clone(), (img.width(), img.height()));
                        }
                        if tab.get() == Tab::Markup
                            && !comparing.get()
                            && let Some(img) = rendered.get().or(source.clone())
                        {
                            markup::MarkupOverlay(history.clone(), markup_ui.clone(), (img.width(), img.height()), shown.watermark.clone());
                        }
                        if tab.get() == Tab::Crop
                            && let Some(img) = rendered.get()
                        {
                            match (whole, rendered_whole.get()) {
                                (true, true) => crop::FreeFrame(history.clone(), img.width(), img.height()),
                                (false, false) => crop::CropFrame(history.clone(), crop_ui.clone(), img.width(), img.height()),
                                _ => {}
                            }
                        }
                        if tab.get() == Tab::Ai
                            && let Some(img) = source.clone()
                        {
                            ai::AiCanvas(ai.clone(), img.width(), img.height(), bases.get().full(history.get().current().base));
                        }
                        },
                    );
                    if saving.get() == Saving::Busy || ai.get().busy {
                        IndeterminateCircularProgressIndicator();
                    }
                    // before / after, on the picture's bottom-right corner: the original while on
                    let density = LocalDensity.current();
                    let (aw, ah) = area_size.get();
                    let dims = picture.as_ref().map_or((1, 1), |i| (i.width(), i.height()));
                    let (cx, cy) = picture_corner((aw, ah), density.to_px(16.dp()), dims);
                    let c = comparing.clone();
                    Box(
                        modifier = Modifier
                            .align(Alignment::BottomEnd)
                            .padding_sides(end = Dp((aw - cx).max(0.0) / density.density) + 8.dp(), bottom = Dp((ah - cy).max(0.0) / density.density) + 8.dp()),
                        content = move || {
                            let c = c.clone();
                            IconToggleButton(
                                checked = c.get(),
                                on_checked_change = move |v| c.set(v),
                                modifier = Modifier.size(40.dp()).clip(CircleShape).background(Color::Black.copy(alpha = 0.45)),
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Compare(), Some(string_resource(Res::string::compare())), tint = Color::White),
                            );
                        },
                    );
                },
            );
            let tools = || {
            if saving.get() == Saving::Failed {
                Text(
                    string_resource(Res::string::save_failed()),
                    color = MaterialTheme::color_scheme().error,
                    modifier = Modifier.padding(8.dp()),
                );
            }
            match tab.get() {
                Tab::Crop => crop::CropTools(history.clone(), crop_ui.clone(), source.clone().map(|s| (s.width(), s.height()))),
                Tab::Adjust => adjust::AdjustTools(history.clone()),
                Tab::Filters => filters::FilterTools(history.clone(), source.clone()),
                Tab::Layers => layers::LayersTools(history.clone(), layer_ui.clone()),
                Tab::Markup => markup::MarkupTools(markup_ui.clone()),
                Tab::Beauty => {
                    beauty::FindFaces(history.clone(), bases.clone(), beauty_ui.clone());
                    beauty::BeautyTools(history.clone(), beauty_ui.clone());
                }
                Tab::Watermark => watermark::WatermarkTools(history.clone(), rendered.get().or(source.clone()), wm_ctx.clone(), wm_editing.clone()),
                Tab::Ai => ai::AiTools(history.clone(), bases.clone(), ai.clone()),
            }
            Tabs(tab.clone());
            };
            if wide {
                Column(modifier = Modifier.width(360.dp()).fill_max_height(), content = || tools());
            } else {
                tools();
            }
            };
            if wide {
                Row(modifier = Modifier.fill_max_width().weight(1.0), content = || area());
            } else {
                area();
            }
            if asking_discard.get() {
                let (a, b, close) = (asking_discard.clone(), asking_discard.clone(), on_close.clone());
                AlertDialog(
                    on_dismiss_request = move || a.set(false),
                    modifier = crate::ui::glass::dialog(),
                    container_color = Color::Transparent,
                    tonal_elevation = 0.dp(),
                    title = Some(Rc::new(|| Text(string_resource(Res::string::discard_title())))),
                    confirm_button = move || {
                        let close = close.clone();
                        TextButton(on_click = move || close(), content = || Text(string_resource(Res::string::discard())));
                    },
                    dismiss_button = Some(Rc::new(move || {
                        let b = b.clone();
                        TextButton(on_click = move || b.set(false), content = || Text(string_resource(Res::string::keep_editing())));
                    })),
                );
            }
        },
    );
}

/// The bottom-right corner of a picture of `img` pixels fitted in an area of `area` (less `pad` all round), in the
/// middle of it.
fn picture_corner(area: (f32, f32), pad: f32, img: (u32, u32)) -> (f32, f32) {
    let room = ((area.0 - 2.0 * pad).max(0.0), (area.1 - 2.0 * pad).max(0.0));
    let shape = img.0.max(1) as f32 / img.1.max(1) as f32;
    let (w, h) = (room.0.min(room.1 * shape), room.1.min(room.0 / shape));
    ((area.0 + w) / 2.0, (area.1 + h) / 2.0)
}

/// The picture, its pixels handed to the renderer once per render.
#[kompozable]
fn Preview(img: Arc<RgbaImage>) {
    let bitmap = remember_keyed(Same(img.clone()), || {
        ImageBitmap::from_pixels(img.width() as i32, img.height() as i32, img.as_raw().clone())
    });
    if let Some(bitmap) = bitmap {
        BitmapImage(bitmap, None, modifier = Modifier.fill_max_size().padding(16.dp()), content_scale = ContentScale::Fit);
    }
}

#[kompozable]
fn TopBar(history: MutableState<History>, on_close: Rc<dyn Fn()>, on_save: Rc<dyn Fn(bool)>, busy: bool) {
    let menu = remember(|| mutable_state_of(false));
    Row(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(8.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let close = on_close.clone();
            IconButton(
                on_click = move || close(),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::back())), tint = Color::White),
            );
            // (a thin line between leaving and undoing)
            Box(modifier = Modifier.padding_hv(4.dp(), 0.dp()).width(1.dp()).height(22.dp()).background(Color::White.copy(alpha = 0.35)));
            let h = history.get();
            let (u, r) = (history.clone(), history.clone());
            IconButton(
                on_click = move || {
                    let mut x = u.get();
                    x.undo();
                    u.set(x);
                },
                enabled = h.can_undo(),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::Undo(), Some(string_resource(Res::string::undo())), tint = Color::White),
            );
            IconButton(
                on_click = move || {
                    let mut x = r.get();
                    x.redo();
                    r.set(x);
                },
                enabled = h.can_redo(),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::Redo(), Some(string_resource(Res::string::redo())), tint = Color::White),
            );
            Spacer(modifier = Modifier.weight(1.0));
            let m = menu.clone();
            let can_save = !busy && history.get().changed();
            Box(content = move || {
                // (asked each time, or as the settings say)
                let (m2, s0) = (m.clone(), on_save.clone());
                TextButton(
                    on_click = move || match crate::settings::get().save_as {
                        SaveAs::Ask => m2.set(true),
                        SaveAs::Copy => s0(false),
                        SaveAs::Over => s0(true),
                    },
                    enabled = can_save,
                    content = move || {
                        Text(
                            string_resource(Res::string::save()),
                            color = if can_save { Color::White } else { Color::White.copy(alpha = 0.4) },
                            style = MaterialTheme::typography().title_medium,
                        )
                    },
                );
                let (m3, m4, m5, s1, s2) = (m.clone(), m.clone(), m.clone(), on_save.clone(), on_save.clone());
                DropdownMenu(
                    expanded = m.get(),
                    on_dismiss_request = move || m3.set(false),
                    modifier = crate::ui::glass::menu(),
                    container_color = Color::Transparent,
                    shadow_elevation = 0.dp(),
                    tonal_elevation = 0.dp(),
                    content = move || {
                        let (m4, m5, s1, s2) = (m4.clone(), m5.clone(), s1.clone(), s2.clone());
                        DropdownMenuItem(
                            text = || Text(string_resource(Res::string::save_copy())),
                            on_click = move || {
                                m4.set(false);
                                s1(false);
                            },
                        );
                        DropdownMenuItem(
                            text = || Text(string_resource(Res::string::save_overwrite())),
                            on_click = move || {
                                m5.set(false);
                                s2(true);
                            },
                        );
                    },
                );
            });
        },
    );
}

/// The sections, in the order they are shown.
const TABS: [Tab; 8] = [Tab::Ai, Tab::Crop, Tab::Adjust, Tab::Filters, Tab::Beauty, Tab::Layers, Tab::Markup, Tab::Watermark];

#[kompozable]
fn Tabs(tab: MutableState<Tab>) {
    let names: Vec<String> = TABS
        .iter()
        .map(|t| {
            string_resource(match t {
                Tab::Ai => Res::string::tab_ai(),
                Tab::Crop => Res::string::tab_crop(),
                Tab::Adjust => Res::string::tab_adjust(),
                Tab::Filters => Res::string::tab_filters(),
                Tab::Layers => Res::string::tab_layers(),
                Tab::Markup => Res::string::tab_markup(),
                Tab::Beauty => Res::string::tab_beauty(),
                Tab::Watermark => Res::string::tab_watermark(),
            })
        })
        .collect();
    let chosen = TABS.iter().position(|t| *t == tab.get()).unwrap_or(0);
    tiles::SectionStrip(names, chosen, Rc::new(move |i| tab.set(TABS[i])));
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    #[test]
    fn the_compare_button_sits_at_the_fitted_pictures_bottom_right() {
        // a wide photo in a tall area: as wide as the area less its padding, in the middle up and down
        assert_eq!(picture_corner((400.0, 800.0), 16.0, (2000, 1000)), (384.0, 492.0));
        // a tall photo in a wide area: as tall as it, in the middle sideways
        assert_eq!(picture_corner((800.0, 400.0), 16.0, (1000, 2000)), (492.0, 384.0));
    }

    #[test]
    fn an_area_not_measured_yet_puts_it_in_its_corner() {
        assert_eq!(picture_corner((0.0, 0.0), 16.0, (1000, 1000)), (0.0, 0.0));
    }
}

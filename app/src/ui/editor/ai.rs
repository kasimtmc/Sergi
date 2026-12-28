//! The AI tab: remove the background, select by tapping (keep it or remove it), erase by painting, enhance,
//! colorize, art styles, pencil drawing. Each makes a new base picture (full size, on a worker) that undo takes back; the models run on the device (sergi-ai).

use super::Bases;
use super::crop::fitted;
use crate::Res;
use crate::platform::bridge;
use ::image::{GrayImage, Rgba, RgbaImage, imageops};
use sergi_ai::{Feature, Models, Point, Style, background, colorize, enhance, erase, face, select::Segmenter, style};
use sergi_edit::History;
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerInputChange, PointerInputScope};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    None,
    Select,
    Brush,
    Styles,
    Portrait,
    Sky,
}

/// Portrait blur's strengths (light, medium, strong).
const PORTRAIT: [f32; 3] = [0.35, 0.65, 1.0];

/// A style's name.
fn style_name(s: Style) -> String {
    string_resource(match s {
        Style::Mosaic => Res::string::style_mosaic(),
        Style::Candy => Res::string::style_candy(),
        Style::RainPrincess => Res::string::style_rain_princess(),
        Style::Udnie => Res::string::style_udnie(),
        Style::Pointilism => Res::string::style_pointilism(),
    })
}

/// The brush's radius, as a share of the picture's width.
const BRUSH: f32 = 0.035;

#[derive(Clone, Default)]
pub struct AiState {
    pub mode: Mode,
    /// Select's taps (the picture's full-size pixels; positive adds).
    pub points: Vec<Point>,
    pub subtract: bool,
    /// The selection the taps make (full size).
    pub mask: Option<Arc<GrayImage>>,
    /// The eraser's strokes (each a run of points, fractions of the picture 0..1).
    pub strokes: Vec<Vec<(f32, f32)>>,
    pub busy: bool,
    pub error: Option<String>,
    /// Select's encoded picture (which picture: its address, and the segmenter), made at the first tap.
    pub segmenter: Option<(usize, Arc<Segmenter>)>,
    /// A tool whose models aren't here yet: the question whether to download them.
    pub asking: Option<Action>,
    /// A tool waiting for its models' download: it runs once they are here.
    pub waiting: Option<Action>,
}

/// What a tool's button does (kept while its models are asked for and downloaded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Background,
    Select,
    Brush,
    Styles,
    Style(Style),
    /// Portrait blur: its mode, and one of [`PORTRAIT`]'s strengths (by index).
    Portraits,
    Portrait(usize),
    /// Sky replacement: its mode, and a painted sky.
    Skies,
    Sky(sergi_edit::sky::Sky),
    Enhance,
    Upscale,
    Colorize,
    Sketch,
    Faces,
    /// Select's "keep the selection".
    Cut,
    /// Select's "remove the selection".
    EraseSelection,
    /// The eraser's "apply".
    ApplyBrush,
}

impl Action {
    /// The models it needs (Select brings the eraser's too: its "remove" is what it is mostly for).
    fn features(self) -> &'static [Feature] {
        match self {
            Action::Background | Action::Portraits | Action::Portrait(_) => &[Feature::Background],
            Action::Select | Action::EraseSelection => &[Feature::Select, Feature::Erase],
            Action::Cut => &[Feature::Select],
            Action::Brush | Action::ApplyBrush => &[Feature::Erase],
            Action::Styles | Action::Style(_) => &[Feature::Styles],
            Action::Enhance | Action::Upscale => &[Feature::Enhance],
            Action::Colorize => &[Feature::Colorize],
            Action::Skies | Action::Sky(_) => &[Feature::Sky],
            Action::Sketch => &[Feature::Sketch],
            Action::Faces => &[Feature::Faces],
        }
    }

    /// Its features whose models aren't here.
    fn missing(self, m: &Models) -> Vec<Feature> {
        self.features().iter().copied().filter(|f| !m.has(*f)).collect()
    }
}

impl PartialEq for AiState {
    fn eq(&self, o: &AiState) -> bool {
        self.mode == o.mode
            && self.points == o.points
            && self.subtract == o.subtract
            && self.mask.as_ref().map(Arc::as_ptr) == o.mask.as_ref().map(Arc::as_ptr)
            && self.strokes == o.strokes
            && self.busy == o.busy
            && self.error == o.error
            && self.segmenter.as_ref().map(|s| (s.0, Arc::as_ptr(&s.1))) == o.segmenter.as_ref().map(|s| (s.0, Arc::as_ptr(&s.1)))
            && self.asking == o.asking
            && self.waiting == o.waiting
    }
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

/// A tool's result as the edit's new base (one undo step).
fn adopt(history: &MutableState<History>, bases: &MutableState<Bases>, img: RgbaImage) {
    let mut b = bases.get();
    let n = b.push(img);
    bases.set(b);
    let mut h = history.get();
    let mut s = h.current().clone();
    s.base = n;
    h.push(s);
    history.set(h);
}

/// Runs `job` (on a worker) on the current base; its picture becomes the new base.
fn run(
    scope: &CoroutineScope,
    history: &MutableState<History>,
    bases: &MutableState<Bases>,
    ai: &MutableState<AiState>,
    job: impl FnOnce(&Models, Arc<RgbaImage>, &AiState) -> Result<RgbaImage, sergi_ai::Error> + Send + 'static,
) {
    let Some(base) = bases.get().full(history.get().current().base) else { return };
    let mut st = ai.get();
    st.busy = true;
    st.error = None;
    ai.set(st);
    let (history, bases, ai) = (history.clone(), bases.clone(), ai.clone());
    let snapshot = ai.get();
    scope.launch(async move {
        let result = with_context_background(Dispatchers::Default, move || async move {
            job(&models(), base, &snapshot).map_err(|e| e.to_string())
        })
        .await;
        let mut st = ai.get();
        st.busy = false;
        match result {
            Ok(img) => {
                adopt(&history, &bases, img);
                st.points.clear();
                st.mask = None;
                st.strokes.clear();
                st.segmenter = None;
            }
            Err(e) => st.error = Some(e),
        }
        ai.set(st);
    });
}

/// What a tool's action needs to run: the editor's states and the texts its errors say.
#[derive(Clone)]
struct Tools {
    scope: CoroutineScope,
    history: MutableState<History>,
    bases: MutableState<Bases>,
    ai: MutableState<AiState>,
    selection_old: String,
    no_face: String,
    no_sky: String,
}

impl Tools {
    /// A tool's button pressed: it runs, or (its models not here) the question whether to download them.
    fn request(&self, action: Action) {
        // a mode's chip pressed again: the mode ends (nothing to download for that)
        let mode = match action {
            Action::Select => Some(Mode::Select),
            Action::Brush => Some(Mode::Brush),
            Action::Styles => Some(Mode::Styles),
            Action::Portraits => Some(Mode::Portrait),
            Action::Skies => Some(Mode::Sky),
            _ => None,
        };
        if let Some(mode) = mode
            && self.ai.get().mode == mode
        {
            let mut s = self.ai.get();
            s.mode = Mode::None;
            self.ai.set(s);
            return;
        }
        if action.missing(&models()).is_empty() {
            self.perform(action);
        } else {
            let mut s = self.ai.get();
            s.asking = Some(action);
            s.error = None;
            self.ai.set(s);
        }
    }

    /// The question answered yes: the missing models download, the tool runs once they are here.
    fn download(&self, action: Action) {
        for f in action.missing(&models()) {
            crate::downloads::start(f);
        }
        let mut s = self.ai.get();
        s.asking = None;
        s.waiting = Some(action);
        self.ai.set(s);
    }

    fn set_mode(&self, mode: Mode) {
        let mut s = self.ai.get();
        s.mode = mode;
        self.ai.set(s);
    }

    fn perform(&self, action: Action) {
        let (sc, h, b, a) = (&self.scope, &self.history, &self.bases, &self.ai);
        match action {
            Action::Select => self.set_mode(Mode::Select),
            Action::Brush => self.set_mode(Mode::Brush),
            Action::Styles => self.set_mode(Mode::Styles),
            Action::Portraits => self.set_mode(Mode::Portrait),
            Action::Skies => self.set_mode(Mode::Sky),
            Action::Sky(sky) => {
                let no_sky = self.no_sky.clone();
                run(sc, h, b, a, move |m, base, _| {
                    let mask = sergi_ai::sky::mask(m, &base)?;
                    // (too little sky to replace: say so)
                    let seen = mask.pixels().filter(|p| p[0] > 128).count();
                    if seen < (base.width() * base.height()) as usize / 50 {
                        return Err(no_sky.into());
                    }
                    let painted = sergi_edit::sky::paint(sky, base.width(), base.height());
                    Ok(sergi_edit::sky::replace(&base, &mask, &painted))
                })
            }
            Action::Portrait(n) => run(sc, h, b, a, move |m, base, _| {
                let matte = background::matte(m, &base)?;
                Ok(sergi_edit::portrait::blur_behind(&base, &matte, PORTRAIT[n]))
            }),
            Action::Background => run(sc, h, b, a, |m, base, _| {
                let matte = background::matte(m, &base)?;
                Ok(background::cut_out(&base, &matte))
            }),
            Action::Style(s) => run(sc, h, b, a, move |m, base, _| style::stylize(m, &base, s)),
            Action::Enhance => run(sc, h, b, a, |m, base, _| enhance::enhance(m, &base)),
            Action::Upscale => run(sc, h, b, a, |m, base, _| enhance::upscale(m, &base)),
            Action::Colorize => run(sc, h, b, a, |m, base, _| colorize::colorize(m, &base)),
            Action::Sketch => run(sc, h, b, a, |m, base, _| style::sketch(m, &base)),
            Action::Faces => {
                let no_face = self.no_face.clone();
                run(sc, h, b, a, move |m, base, _| {
                    if face::detect(m, &base)?.is_empty() {
                        return Err(no_face.into());
                    }
                    face::restore_faces(m, &base)
                })
            }
            // (undo can change the picture under a selection: its size then differs)
            Action::Cut => {
                let old = self.selection_old.clone();
                run(sc, h, b, a, move |_, base, st| {
                    let mask = st.mask.clone().ok_or("no selection")?;
                    if mask.dimensions() != base.dimensions() {
                        return Err(old.into());
                    }
                    Ok(background::cut_out(&base, &mask))
                })
            }
            Action::EraseSelection => {
                let old = self.selection_old.clone();
                run(sc, h, b, a, move |m, base, st| {
                    let mask = st.mask.clone().ok_or("no selection")?;
                    if mask.dimensions() != base.dimensions() {
                        return Err(old.into());
                    }
                    erase::erase(m, &base, &mask)
                })
            }
            Action::ApplyBrush => run(sc, h, b, a, |m, base, st| {
                let mask = sergi_ai::brush::mask(&st.strokes, base.width(), base.height(), BRUSH);
                erase::erase(m, &base, &mask)
            }),
        }
    }
}

/// A tool's tile: what it does, its label, its icon, the mode it shows as selected in (a mode's tool), its colour.
type Chip = (Action, StringResource, fn() -> ImageVector, Option<Mode>, Color);

/// "341 MB".
fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes as f64 / 1_000_000.0).round() as u64)
}

#[kompozable]
pub fn AiTools(history: MutableState<History>, bases: MutableState<Bases>, ai: MutableState<AiState>) {
    let tools = Tools {
        scope: remember_coroutine_scope(),
        history: history.clone(),
        bases: bases.clone(),
        ai: ai.clone(),
        selection_old: string_resource(Res::string::ai_selection_old()),
        no_face: string_resource(Res::string::ai_no_face()),
        no_sky: string_resource(Res::string::ai_no_sky()),
    };
    let st = ai.get();
    let downloads = crate::downloads::downloads();
    // A tool waiting for its models: it runs once they are all here; a failed download ends the wait.
    let t = tools.clone();
    let failed_text = string_resource(Res::string::download_failed());
    let jobs = downloads.clone();
    LaunchedEffect((downloads.clone(), st.waiting), async move {
        let Some(action) = t.ai.get().waiting else { return };
        let m = models();
        if action.missing(&m).is_empty() {
            let mut s = t.ai.get();
            s.waiting = None;
            t.ai.set(s);
            t.perform(action);
        } else if action.features().iter().any(|f| matches!(jobs.jobs.get(f), Some(crate::downloads::Download::Failed(_)))) {
            let mut s = t.ai.get();
            s.waiting = None;
            s.error = Some(failed_text.clone());
            t.ai.set(s);
        }
    });
    let busy = st.busy || st.waiting.is_some();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            if let Some(e) = st.error.clone() {
                Text(string_resource_formatted(Res::string::ai_failed(), &[&e]), color = MaterialTheme::color_scheme().error, max_lines = 2);
            }
            if st.busy {
                Text(string_resource(Res::string::ai_working()), color = Color::White);
            }
            // a tool's models downloading: how far
            if let Some(action) = st.waiting {
                let (mut done, mut total) = (0u64, 0u64);
                for f in action.features() {
                    match downloads.jobs.get(f) {
                        Some(crate::downloads::Download::Running { done: d, total: t }) => {
                            done += d;
                            total += t;
                        }
                        _ => {
                            done += f.size();
                            total += f.size();
                        }
                    }
                }
                let share = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                Text(
                    string_resource_formatted(Res::string::model_downloading(), &[&megabytes(done), &megabytes(total)]),
                    color = Color::White,
                );
                LinearProgressIndicator(move || share, modifier = Modifier.fill_max_width());
            }
            match st.mode {
                Mode::Select => {
                    Text(string_resource(Res::string::ai_select_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    // (adding or taking away, and what to do with the selection: one row)
                    let (a1, a2) = (ai.clone(), ai.clone());
                    let has = st.mask.is_some() && !busy;
                    let (t, a3) = (tools.clone(), ai.clone());
                    Row(
                        modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                        vertical_alignment = Alignment::CenterVertically,
                        content = move || {
                            let (a1, a2) = (a1.clone(), a2.clone());
                            FilterChip(selected = !st.subtract, on_click = move || { let mut s = a1.get(); s.subtract = false; a1.set(s); }, label = || Text(string_resource(Res::string::ai_add())));
                            FilterChip(selected = st.subtract, on_click = move || { let mut s = a2.get(); s.subtract = true; a2.set(s); }, label = || Text(string_resource(Res::string::ai_subtract())));
                            let (t1, t2, a3) = (t.clone(), t.clone(), a3.clone());
                            Button(enabled = has, on_click = move || t1.request(Action::Cut), content = || Text(string_resource(Res::string::ai_cut())));
                            Button(enabled = has, on_click = move || t2.request(Action::EraseSelection), content = || Text(string_resource(Res::string::ai_erase())));
                            TextButton(
                                on_click = move || { let mut s = a3.get(); s.points.clear(); s.mask = None; a3.set(s); },
                                content = || Text(string_resource(Res::string::ai_clear())),
                            );
                        },
                    );
                }
                Mode::Brush => {
                    Text(string_resource(Res::string::ai_brush_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let has = !st.strokes.is_empty() && !busy;
                    let (t, a2) = (tools.clone(), ai.clone());
                    Row(
                        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                        content = move || {
                            let (t, a2) = (t.clone(), a2.clone());
                            Button(enabled = has, on_click = move || t.request(Action::ApplyBrush), content = || Text(string_resource(Res::string::ai_apply())));
                            TextButton(
                                on_click = move || { let mut s = a2.get(); s.strokes.clear(); a2.set(s); },
                                content = || Text(string_resource(Res::string::ai_clear())),
                            );
                        },
                    );
                }
                Mode::Styles => {
                    Text(string_resource(Res::string::ai_styles_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let t = tools.clone();
                    super::tiles::TileRow(Rc::new(move |this: &mut LazyListScope| {
                        use super::tiles::tint;
                        for (s, color) in Style::ALL.into_iter().zip([tint::ORANGE, tint::PINK, tint::BLUE, tint::PURPLE, tint::YELLOW]) {
                            let t = t.clone();
                            this.item(content = move || {
                                let t = t.clone();
                                super::tiles::ToolTile(
                                    crate::ui::icons::Palette(),
                                    style_name(s),
                                    color,
                                    Rc::new(move || t.request(Action::Style(s))),
                                    enabled = !busy,
                                );
                            });
                        }
                    }));
                }
                Mode::Portrait => {
                    Text(string_resource(Res::string::ai_portrait_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let t = tools.clone();
                    super::tiles::TileRow(Rc::new(move |this: &mut LazyListScope| {
                        use super::tiles::tint;
                        let names = [Res::string::ai_portrait_light(), Res::string::ai_portrait_medium(), Res::string::ai_portrait_strong()];
                        for (n, label) in names.into_iter().enumerate() {
                            let t = t.clone();
                            this.item(content = move || {
                                let t = t.clone();
                                super::tiles::ToolTile(
                                    crate::ui::icons::BlurOn(),
                                    string_resource(label.clone()),
                                    tint::BLUE,
                                    Rc::new(move || t.request(Action::Portrait(n))),
                                    enabled = !busy,
                                );
                            });
                        }
                    }));
                }
                Mode::Sky => {
                    Text(string_resource(Res::string::ai_sky_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let t = tools.clone();
                    super::tiles::TileRow(Rc::new(move |this: &mut LazyListScope| {
                        use super::tiles::tint;
                        use sergi_edit::sky::Sky;
                        for sky in Sky::ALL {
                            let t = t.clone();
                            let (icon, label, color): (fn() -> ImageVector, _, _) = match sky {
                                Sky::Clear => (|| crate::ui::icons::WbSunny(), Res::string::sky_clear(), tint::BLUE),
                                Sky::Clouds => (|| crate::ui::icons::FilterDrama(), Res::string::sky_clouds(), tint::TEAL),
                                Sky::Golden => (|| crate::ui::icons::WbTwilight(), Res::string::sky_golden(), tint::YELLOW),
                                Sky::Sunset => (|| crate::ui::icons::WbTwilight(), Res::string::sky_sunset(), tint::ORANGE),
                                Sky::Dusk => (|| crate::ui::icons::Bedtime(), Res::string::sky_dusk(), tint::PURPLE),
                                Sky::Night => (|| crate::ui::icons::NightsStay(), Res::string::sky_night(), tint::GREY),
                            };
                            this.item(content = move || {
                                let t = t.clone();
                                super::tiles::ToolTile(icon(), string_resource(label.clone()), color, Rc::new(move || t.request(Action::Sky(sky))), enabled = !busy);
                            });
                        }
                    }));
                }
                Mode::None => {}
            }
            // every tool, its models here or not (not: asked for when it is pressed)
            let mode = st.mode;
            let t = tools.clone();
            super::tiles::TileRow(Rc::new(move |this: &mut LazyListScope| {
                use super::tiles::tint;
                let chips: [Chip; 12] = [
                    (Action::Background, Res::string::ai_remove_background(), || crate::ui::icons::PersonRemove(), None, tint::CYAN),
                    (Action::Portraits, Res::string::ai_portrait(), || crate::ui::icons::BlurOn(), Some(Mode::Portrait), tint::BLUE),
                    (Action::Skies, Res::string::ai_sky(), || crate::ui::icons::Landscape(), Some(Mode::Sky), tint::TEAL),
                    (Action::Select, Res::string::ai_select(), || crate::ui::icons::TouchApp(), Some(Mode::Select), tint::GREEN),
                    (Action::Brush, Res::string::ai_brush(), || crate::ui::icons::Brush(), Some(Mode::Brush), tint::RED),
                    (Action::Enhance, Res::string::ai_enhance(), || crate::ui::icons::AutoFixHigh(), None, tint::TEAL),
                    (Action::Upscale, Res::string::ai_upscale(), || crate::ui::icons::ZoomOutMap(), None, tint::BLUE),
                    (Action::Colorize, Res::string::ai_colorize(), || crate::ui::icons::Colorize(), None, tint::ORANGE),
                    (Action::Styles, Res::string::ai_styles(), || crate::ui::icons::Palette(), Some(Mode::Styles), tint::PURPLE),
                    (Action::Faces, Res::string::ai_faces(), || crate::ui::icons::Face(), None, tint::PINK),
                    (Action::Sketch, Res::string::ai_sketch(), || crate::ui::icons::Draw(), None, tint::YELLOW),
                    (Action::Background, Res::string::models_open(), || crate::ui::icons::Download(), None, tint::GREY),
                ];
                for (i, (action, label, icon, chip_mode, color)) in chips.into_iter().enumerate() {
                    let t = t.clone();
                    this.item(content = move || {
                        let t = t.clone();
                        let text = string_resource(label.clone());
                        if i == 11 {
                            // the models' screen (to see and delete them)
                            super::tiles::ToolTile(icon(), text, color, Rc::new(crate::ui::models::open));
                        } else {
                            super::tiles::ToolTile(
                                icon(),
                                text,
                                color,
                                Rc::new(move || t.request(action)),
                                selected = chip_mode.is_some_and(|cm| mode == cm),
                                enabled = !busy,
                            );
                        }
                    });
                }
            }));
            // the question: download this tool's models?
            if let Some(action) = st.asking {
                let size: u64 = action.missing(&models()).iter().map(|f| f.size()).sum();
                let (t1, t2) = (tools.clone(), tools.clone());
                AlertDialog(
                    on_dismiss_request = move || { let mut s = t1.ai.get(); s.asking = None; t1.ai.set(s); },
                    modifier = crate::ui::glass::dialog(),
                    container_color = Color::Transparent,
                    tonal_elevation = 0.dp(),
                    title = Some(Rc::new(|| Text(string_resource(Res::string::model_ask_title())))),
                    text = Some(Rc::new(move || Text(string_resource_formatted(Res::string::model_ask_text(), &[&megabytes(size)])))),
                    confirm_button = move || {
                        let t = t2.clone();
                        TextButton(on_click = move || t.download(action), content = || Text(string_resource(Res::string::download())));
                    },
                    dismiss_button = Some(Rc::new({
                        let t = tools.clone();
                        move || {
                            let t = t.clone();
                            TextButton(on_click = move || { let mut s = t.ai.get(); s.asking = None; t.ai.set(s); }, content = || Text(string_resource(Res::string::cancel())));
                        }
                    })),
                );
            }
        },
    );
}

/// Over the preview (whose picture is `w` × `h`, the base's small copy): taps for Select, painting for the eraser,
/// and what they make so far (the selection tinted, the eraser's strokes).
#[kompozable]
pub fn AiCanvas(ai: MutableState<AiState>, w: u32, h: u32, full: Option<Arc<RgbaImage>>) {
    let scope = remember_coroutine_scope();
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    let pad = LocalDensity.current().to_px(16.dp());
    let st = ai.get();
    let (fw, fh) = full.as_ref().map_or((w, h), |f| f.dimensions());
    // the selection, tinted, the preview's size
    let overlay = remember_keyed(st.mask.as_ref().map_or(0, |m| Arc::as_ptr(m) as usize), || {
        st.mask.as_ref().and_then(|m| {
            let small = imageops::resize(m.as_ref(), w, h, imageops::FilterType::Nearest);
            let tint = RgbaImage::from_fn(w, h, |x, y| if small.get_pixel(x, y)[0] > 127 { Rgba([60, 140, 255, 120]) } else { Rgba([0, 0, 0, 0]) });
            ImageBitmap::from_pixels(w as i32, h as i32, tint.into_raw())
        })
    });
    let (wf, hf) = (w as f32, h as f32);
    // a point of the box, as a fraction of the picture (None: outside it)
    let to_fraction = move |at: Offset, box_size: (f32, f32)| -> Option<(f32, f32)> {
        let (x0, y0, dw, dh) = fitted(wf, hf, box_size.0, box_size.1, pad);
        let (fx, fy) = ((at.x - x0) / dw, (at.y - y0) / dh);
        ((0.0..=1.0).contains(&fx) && (0.0..=1.0).contains(&fy)).then_some((fx, fy))
    };
    let (a_tap, a_drag, sz1, sz2, sc) = (ai.clone(), ai.clone(), size.clone(), size.clone(), scope.clone());
    let full_tap = full.clone();
    let taps = move |s: PointerInputScope| {
        let (a, sz, sc, full) = (a_tap.clone(), sz1.clone(), sc.clone(), full_tap.clone());
        async move {
            s.detect_tap_gestures()
                .on_tap(move |at| {
                    let mut st = a.get();
                    if st.mode != Mode::Select || st.busy {
                        return;
                    }
                    let (Some((fx, fy)), Some(full)) = (to_fraction(at, sz.get()), full.clone()) else { return };
                    st.points.push(Point { x: fx * fw as f32, y: fy * fh as f32, positive: !st.subtract });
                    st.busy = true;
                    a.set(st.clone());
                    // the encoded picture, if it is this one (undo may have changed the base)
                    let key = Arc::as_ptr(&full) as usize;
                    let cached = st.segmenter.clone().filter(|(k, _)| *k == key);
                    let (a2, points) = (a.clone(), st.points.clone());
                    sc.launch(async move {
                        let result = with_context_background(Dispatchers::Default, move || async move {
                            let seg = match cached {
                                Some((_, s)) => s,
                                None => Arc::new(Segmenter::new(&models(), &full).map_err(|e| e.to_string())?),
                            };
                            let mask = seg.mask(&points).map_err(|e| e.to_string())?;
                            Ok::<_, String>((seg, mask))
                        })
                        .await;
                        let mut st = a2.get();
                        st.busy = false;
                        match result {
                            Ok((seg, mask)) => {
                                st.segmenter = Some((key, seg));
                                st.mask = Some(Arc::new(mask));
                            }
                            Err(e) => st.error = Some(e),
                        }
                        a2.set(st);
                    });
                })
                .await
        }
    };
    let drags = move |s: PointerInputScope| {
        let (a1, a2, sz1, sz2) = (a_drag.clone(), a_drag.clone(), sz2.clone(), sz2.clone());
        async move {
            s.detect_drag_gestures(move |change: &PointerInputChange, _| {
                let mut st = a1.get();
                if st.mode != Mode::Brush || st.busy {
                    return;
                }
                change.consume();
                if let Some(f) = to_fraction(change.position(), sz1.get())
                    && let Some(stroke) = st.strokes.last_mut()
                {
                    stroke.push(f);
                    a1.set(st);
                }
            })
            .on_drag_start(move |at| {
                let mut st = a2.get();
                if st.mode == Mode::Brush
                    && let Some(f) = to_fraction(at, sz2.get())
                {
                    st.strokes.push(vec![f]);
                    a2.set(st);
                }
            })
            .await
        }
    };
    let resized = size.clone();
    Box(
        modifier = Modifier
            .fill_max_size()
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((w as i32, h as i32, 0), taps)
            .pointer_input((w as i32, h as i32, 1), drags),
        content = move || {
            if let Some(b) = overlay.clone() {
                BitmapImage(b, None, modifier = Modifier.fill_max_size().padding(16.dp()), content_scale = ContentScale::Fit);
            }
            let strokes = st.strokes.clone();
            if !strokes.is_empty() {
                Canvas(modifier = Modifier.fill_max_size(), on_draw = move |scope: &mut DrawScope| {
                    let (bw, bh) = (scope.size().width, scope.size().height);
                    let (x0, y0, dw, dh) = fitted(wf, hf, bw, bh, pad);
                    // one path of all strokes, a round-capped line as wide as the brush: no darker overlaps
                    let mut path = Path::new();
                    for stroke in strokes.iter() {
                        let Some(&(fx, fy)) = stroke.first() else { continue };
                        path.move_to(x0 + fx * dw, y0 + fy * dh);
                        // (a single touch: a dot)
                        path.line_to(x0 + fx * dw + 0.01, y0 + fy * dh);
                        for &(fx, fy) in stroke.iter().skip(1) {
                            path.line_to(x0 + fx * dw, y0 + fy * dh);
                        }
                    }
                    let style = DrawStyle::Stroke(Stroke::new(2.0 * BRUSH * dw, Stroke::DefaultMiter, StrokeCap::Round, StrokeJoin::Round, None));
                    kompoz::named_args!(scope.draw_path(&path, Color::new(1.0, 0.3, 0.3, 1.0), alpha = 0.5, style = style));
                });
            }
        },
    );
}

//! The video editor (Plan 7): the video over a timeline that scrolls under a fixed playhead: its channels one under
//! another (up to three of video, each over the one before it, and three of sound), the one touched tall with its
//! frames, the others thin; their parts split, deleted, moved, trimmed by their yellow handles; undo and redo. "Save" writes a copy next to the video: without re-encoding when only cut, turned and muted (the platform's
//! `edit_video`), else re-encoded by Media3 Transformer (`export_video`). The original is untouched.
//!
//! The preview is KompozR's composition player: the edit played as it will be exported (the export's own
//! composition, without the texts, which are drawn over the picture where they are moved), set again at each change.

use crate::Res;
use crate::platform::bridge;
use crate::player::own::{uri_of, use_own_engine};
use crate::ui::editor::tiles::{ACCENT, TileRow, ToolTile};
use crate::ui::labels::duration_text;
use sergi_edit::video::{MAX_CHANNELS, Placement, SPEEDS, Segment, VideoEdit};
use sergi_index::{MediaItem, MediaKind};
use kompoz::media_engine::probe_media;
use kompoz::media_player::{VideoPlayerState, VideoPlayerSurface};
use kompoz::media_transformer::{CompositionPlayer, remember_composition_player};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::input::PointerInputScope;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// Frames of the source made for the timeline.
const FRAMES: usize = 12;
/// The timeline's scale: dp per second.
const DP_PER_SECOND: f32 = 60.0;
/// A frame tile's width on the timeline (dp).
const TILE_DP: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Saving {
    No,
    Busy,
    Failed,
}

/// The tool bar: the main tools; the editor's menu (back, video, sound); its video tools (and their speed row); its
/// sound tools (and their fades' rows); the main bar's other tools.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bar {
    Main,
    Edit,
    Video,
    Speed,
    Sound,
    FadeIn,
    FadeOut,
    Adjust(sergi_edit::Tool),
    Filters,
    Crop,
    Text,
}

impl Bar {
    /// The sound tools: the timeline shows the sound channels too.
    fn of_sound(self) -> bool {
        matches!(self, Bar::Sound | Bar::FadeIn | Bar::FadeOut)
    }
    /// The video tools: a channel put over the others is placed in the preview.
    fn of_video(self) -> bool {
        matches!(self, Bar::Video | Bar::Speed)
    }
}

/// A channel on the timeline: one of video (0 the bottom one) or one of sound.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lane {
    Video(usize),
    Sound(usize),
}

/// What a channel's plus adds to: a channel there is, or a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Add {
    Video(Option<usize>),
    Sound(Option<usize>),
}

/// A channel's height on the timeline (dp): the one touched, and the others.
const TALL: f32 = 60.0;
const THIN: f32 = 22.0;
/// The longest sound fade (ms).
const FADE_MS: f32 = 5000.0;

/// The light and colour tools a video takes (per pixel: not sharpness, not vignette).
const VIDEO_TOOLS: [sergi_edit::Tool; 7] = [
    sergi_edit::Tool::Exposure,
    sergi_edit::Tool::Contrast,
    sergi_edit::Tool::Highlights,
    sergi_edit::Tool::Shadows,
    sergi_edit::Tool::Temperature,
    sergi_edit::Tool::Tint,
    sergi_edit::Tool::Saturation,
];

/// What the timeline tells the preview while one of a part's ends is dragged: the channel, the part and the time of
/// its clip (ms) to show, or none at the drag's end.
type Trim = Rc<dyn Fn(Option<(usize, usize, f32)>)>;

/// The edits made, for undo and redo.
#[derive(Clone, Debug, PartialEq)]
struct Edits {
    list: Vec<VideoEdit>,
    at: usize,
}

impl Edits {
    fn current(&self) -> &VideoEdit {
        &self.list[self.at]
    }
    fn push(&mut self, mut e: VideoEdit) {
        // (the pane edits the first channel as one row: its parts back to back, whatever was changed)
        e.pack(0);
        self.list.truncate(self.at + 1);
        self.list.push(e);
        self.at = self.list.len() - 1;
    }
}

/// MediaMuxer writes MP4 (and 3GP): those can be cut without re-encoding.
fn lossless_format(item: &MediaItem) -> bool {
    matches!(item.mime.as_str(), "video/mp4" | "video/3gpp" | "video/quicktime")
}

#[kompozable]
pub fn VideoEditor(item: MediaItem, items: Arc<[MediaItem]>, on_close: Rc<dyn Fn()>) {
    use_own_engine();
    let player = remember_composition_player(CompositionPlayer::Builder);
    let close = on_close.clone();
    BackHandler(on_back = move || close());
    // the video's size as shown (turned as its file says) and its length, read once; the library's where they can't be
    let source = remember_keyed(item.id, || mutable_state_of(None::<((u32, u32), f32)>));
    let (read, it) = (source.clone(), item.clone());
    LaunchedEffect(item.id, async move {
        let m = probe_media(uri_of(&it.path)).await;
        let size = m
            .as_ref()
            .and_then(|m| m.video.as_ref())
            .map(|v| (v.width.max(0) as u32, v.height.max(0) as u32))
            .filter(|s| s.0 > 0 && s.1 > 0)
            .unwrap_or((it.width, it.height));
        let length = m.and_then(|m| m.duration_ms).filter(|d| *d > 0).unwrap_or(it.duration_ms as i64);
        read.set(Some((size, length.max(1) as f32)));
    });
    let known = source.get().is_some();
    let (own_size, source_length) = source.get().unwrap_or(((item.width, item.height), (item.duration_ms as f32).max(1.0)));
    let edits = remember_keyed(item.id, || mutable_state_of(None::<Edits>));
    // (made once the length is known)
    let e0 = edits.clone();
    SideEffect(move || {
        if known && e0.get().is_none() {
            e0.set(Some(Edits { list: vec![VideoEdit::new(source_length)], at: 0 }));
        }
    });
    let history = edits.get().unwrap_or(Edits { list: vec![VideoEdit::new(source_length)], at: 0 });
    let edit = history.current().clone();
    let total = edit.length();
    // (each clip's file: 0 the video edited)
    let paths: Rc<Vec<String>> = Rc::new(std::iter::once(item.path.clone()).chain(edit.clips.iter().map(|c| c.path.clone())).collect());
    let playhead = remember(|| mutable_state_of(0.0f32));
    let scrubbing = remember(|| mutable_state_of(false));
    let selected = remember(|| mutable_state_of(None::<usize>));
    let bar = remember(|| mutable_state_of(Bar::Main));
    // the channel touched (one that is still there, and of what the timeline shows)
    let active = remember(|| mutable_state_of(Lane::Video(0)));
    let lane = match active.get() {
        Lane::Video(c) if c < edit.channels.len() => Lane::Video(c),
        Lane::Sound(c) if bar.get().of_sound() && c < edit.sounds.len() => Lane::Sound(c),
        _ => Lane::Video(0),
    };
    let kept = remember(|| mutable_state_of::<crate::ui::video_crop::Kept>((crate::ui::editor::crop::Ratio::Free, None)));
    let shown = crate::ui::video_crop::shown_size(own_size, 0, &edit);
    // (the text whose tools are open, in the text bar)
    let chosen_text = remember(|| mutable_state_of(None::<usize>));
    let saving = remember(|| mutable_state_of(Saving::No));
    let progress = remember(|| mutable_state_of(0.0f32));
    // the preview plays the edit: its composition set again where the edit (or what is shown of it) changed, the
    // playhead following it while it plays, and it sought to the playhead where that was moved
    let playing = player.is_playing();
    let paused = !playing;
    let position = player.playback().position_ms() as f32;
    let set = remember(|| Rc::new(RefCell::new(None::<(VideoEdit, (f32, f32))>)));
    let trimming = remember(|| Rc::new(Cell::new(false)));
    let sought = remember(|| Rc::new(Cell::new(0.0f32)));
    // (at the end: back to the start, paused)
    let ended = remember(|| Rc::new(Cell::new(false)));
    let (at_end, ph0, p0) = (ended.clone(), playhead.clone(), player.clone());
    remember(move || {
        p0.set_on_playback_ended(Some(Rc::new(move || {
            at_end.set(true);
            ph0.set(0.0);
        })))
    });
    let uri = uri_of(&item.path);
    let (p, e, ph, sc, cropping) = (player.clone(), edit.clone(), playhead.clone(), scrubbing.clone(), bar.get() == Bar::Crop);
    let (applied, dragging, last, over, source_uri) = (set.clone(), trimming.clone(), sought.clone(), ended.clone(), uri.clone());
    SideEffect(move || {
        if !known || dragging.get() {
            return;
        }
        let key = (e.for_preview(cropping), shown);
        if applied.borrow().as_ref() != Some(&key) {
            match crate::video_export::composition(&key.0, &source_uri, shown) {
                Ok(c) => p.set_composition(c),
                Err(why) => crate::platform::log(&format!("video editor: {why}")),
            }
            *applied.borrow_mut() = Some(key);
        }
        if sc.get() {
            return;
        }
        if over.get() {
            if playing {
                p.pause();
                return;
            }
            over.set(false);
            last.set(f32::NAN);
        }
        if playing {
            let t = position.clamp(0.0, total);
            last.set(t);
            if ph.get() != t {
                ph.set(t);
            }
        } else {
            let t = ph.get().clamp(0.0, total);
            if ph.get() != t {
                ph.set(t);
            }
            if last.get() != t {
                p.seek_to_millis(t as i64);
                last.set(t);
            }
        }
    });
    // an end of a part dragged: its whole clip shown alone at the time dragged to, the edit again at the drag's end
    let trim: Trim = {
        let (p, e, sc, applied, dragging, last, source_uri) = (player.clone(), edit.clone(), scrubbing.clone(), set.clone(), trimming.clone(), sought.clone(), uri.clone());
        Rc::new(move |at| match at {
            Some((channel, part, ms)) if !dragging.get() => {
                dragging.set(true);
                sc.set(true);
                p.pause();
                match crate::video_export::composition(&e.clip_alone(channel, part), &source_uri, shown) {
                    Ok(c) => p.set_composition_from(c, ms as i64),
                    Err(why) => crate::platform::log(&format!("video editor: {why}")),
                }
                *applied.borrow_mut() = None;
            }
            Some((_, _, ms)) => p.seek_to_millis(ms as i64),
            None => {
                if dragging.replace(false) {
                    last.set(f32::NAN);
                    sc.set(false);
                }
            }
        })
    };
    let look_key = (edit.look().adjust, edit.look().filter, edit.look().filter_strength.to_bits());
    // each clip's frames for the timeline, made in the background
    let frames = remember_keyed(item.id, || mutable_state_of(Vec::<Vec<Option<PathBuf>>>::new()));
    let lengths: Vec<f32> = (0..paths.len()).map(|c| edit.clip_length(c)).collect();
    let (fp, f) = (paths.clone(), frames.clone());
    LaunchedEffect((item.id, known, paths.join("\n")), async move {
        for (c, path) in fp.iter().enumerate() {
            if f.get().len() <= c {
                let mut v = f.get();
                v.resize(c + 1, vec![None; FRAMES]);
                f.set(v);
            }
            let tag = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                path.hash(&mut h);
                h.finish()
            };
            for k in 0..FRAMES {
                if f.get()[c][k].is_some() {
                    continue;
                }
                let at_ms = (lengths[c] * (k as f32 + 0.5) / FRAMES as f32) as i64;
                let (path, at) = (path.clone(), format!("{:.3}", at_ms as f32 / 1000.0));
                let out = bridge().cache_dir().join(format!("strip-{tag:x}-{k}.jpg"));
                let made = with_context_background(Dispatchers::IO, {
                    let out = out.clone();
                    move || async move {
                        out.exists() || crate::player::kompoz_frame(&path, at_ms, 160, &out) || crate::player::video_frame(&path, &at, 160, &out)
                    }
                })
                .await;
                if made {
                    let mut v = f.get();
                    v[c][k] = Some(out);
                    f.set(v);
                }
            }
        }
    });
    // the strip's frames with the look (made again as the colours change)
    let looked = remember_keyed(item.id, || mutable_state_of(Vec::<Vec<Option<PathBuf>>>::new()));
    let (lf, le2, raw) = (looked.clone(), edit.clone(), frames.get());
    LaunchedEffect((format!("{look_key:?}"), raw.iter().flatten().filter(|f| f.is_some()).count()), async move {
        let (e, raw) = (le2.clone(), raw.clone());
        let out = with_context_background(Dispatchers::IO, move || async move {
            if !e.has_color() {
                return raw;
            }
            let tag = format!("{:x}", {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                format!("{:?}{:?}{}", e.look().adjust, e.look().filter, e.look().filter_strength).hash(&mut h);
                h.finish()
            });
            raw.iter()
                .map(|clip| {
                    clip.iter()
                        .map(|f| {
                            let f = f.as_ref()?;
                            let to = f.with_file_name(format!("{}-{tag}.jpg", f.file_stem()?.to_string_lossy()));
                            if !to.exists() {
                                let mut img = ::image::open(f).ok()?.to_rgba8();
                                sergi_edit::apply_color(&mut img, &e.look().adjust, e.look().filter.map(|x| (x, e.look().filter_strength)));
                                ::image::DynamicImage::ImageRgba8(img).to_rgb8().save(&to).ok()?;
                            }
                            Some(to)
                        })
                        .collect()
                })
                .collect()
        })
        .await;
        lf.set(out);
    });
    let scope = remember_coroutine_scope();
    let save: Rc<dyn Fn()> = {
        let (item, saving, close, edits, scope) = (item.clone(), saving.clone(), on_close.clone(), edits.clone(), scope.clone());
        let progress = progress.clone();
        let size = own_size;
        Rc::new(move || {
            let Some(h) = edits.get() else { return };
            let e = h.current().clone();
            let frame = crate::ui::video_crop::shown_size(size, 0, &e);
            saving.set(Saving::Busy);
            let (item, saving, close) = (item.clone(), saving.clone(), close.clone());
            let stem = item.path.rsplit('/').next().unwrap_or("video").rsplit_once('.').map_or("video".to_string(), |(s, _)| s.to_string());
            let name = format!("{stem}_{}.mp4", chrono::Local::now().format("%Y%m%d_%H%M%S"));
            scope.launch(async move {
                // (without re-encoding where the platform can; else, or if that fails, exported again)
                let mut done = None;
                if e.is_lossless() && lossless_format(&item) {
                    let (it, s, e, name) = (item.clone(), e.channels[0].segments[0], e.clone(), name.clone());
                    done = with_context_background(Dispatchers::IO, move || async move {
                        bridge().edit_video(&it, s.source_in as i64, s.source_out as i64, e.look().quarter_turns * 90, e.channels[0].mute, &name)
                    })
                    .await;
                }
                if done.is_none() {
                    progress.set(0.0);
                    done = crate::video_export::export(&e, &item, frame, &name, progress).await;
                }
                if done.is_some() { close() } else { saving.set(Saving::Failed) }
            });
        })
    };
    let change: Rc<dyn Fn(VideoEdit)> = {
        let edits = edits.clone();
        Rc::new(move |e: VideoEdit| {
            if let Some(mut h) = edits.get()
                && *h.current() != e
            {
                h.push(e);
                edits.set(Some(h));
            }
        })
    };
    // another video: picked from the library for the channel whose plus was touched (none: a new channel)
    let picking = remember(|| mutable_state_of(None::<Option<usize>>));
    // a sound: a file picked, copied into the cache (a path the engine can read), its length read, then put in the
    // channel whose plus was touched (none: a new one)
    let sound_for = remember(|| Rc::new(Cell::new(None::<usize>)));
    let picked_music = remember(|| mutable_state_of(None::<(String, f32)>));
    let music_picker = {
        let (pm, scope) = (picked_music.clone(), scope.clone());
        Rc::new(remember_file_picker_launcher(
            r#type = FileKitType::File(["mp3", "m4a", "aac", "ogg", "opus", "flac", "wav"]),
            on_result = move |file: Option<PlatformFile>| {
                let Some(file) = file else { return };
                let pm = pm.clone();
                scope.launch(async move {
                    let bytes = file.read_bytes().await;
                    let name = file.name();
                    let copied = with_context_background(Dispatchers::IO, move || async move {
                        let dir = bridge().cache_dir().join("music");
                        std::fs::create_dir_all(&dir).ok()?;
                        let to = dir.join(name);
                        (!bytes.is_empty()).then_some(())?;
                        std::fs::write(&to, &bytes).ok()?;
                        Some(to.to_string_lossy().into_owned())
                    })
                    .await;
                    if let Some(path) = copied {
                        let length = probe_media(path.clone()).await.and_then(|m| m.duration_ms).unwrap_or(0);
                        pm.set(Some((path, length as f32)));
                    }
                });
            },
        ))
    };
    let (pm2, em, cm, to, ph_s, act_s, sel_s) = (picked_music.clone(), edit.clone(), change.clone(), sound_for.clone(), playhead.clone(), active.clone(), selected.clone());
    LaunchedEffect(picked_music.get().map(|(p, _)| p), async move {
        if let Some((path, length)) = pm2.get() {
            let mut n = em.clone();
            // (a file whose length couldn't be read: up to the video's end)
            let length = if length > 0.0 { length } else { n.length() };
            pm2.set(None);
            if let Some((c, i)) = n.add_sound(to.get(), path, length, ph_s.get()) {
                act_s.set(Lane::Sound(c));
                sel_s.set(Some(i));
                cm(n);
            }
        }
    });
    let add: Rc<dyn Fn(Add)> = {
        let (p, to) = (picking.clone(), sound_for.clone());
        Rc::new(move |what| match what {
            Add::Video(channel) => p.set(Some(channel)),
            Add::Sound(channel) => {
                to.set(channel);
                music_picker.launch();
            }
        })
    };
    let busy = saving.get() == Saving::Busy;
    MaterialTheme(
        color_scheme = crate::settings::dark_scheme(),
        content = move || {
            Column(
                modifier = Modifier.fill_max_size().background(Color::Black),
                content = move || {
                    // top: close … save
                    let (close, save) = (on_close.clone(), save.clone());
                    Row(
                        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(8.dp(), 8.dp()),
                        vertical_alignment = Alignment::CenterVertically,
                        content = move || {
                            let close = close.clone();
                            IconButton(
                                on_click = move || close(),
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::back())), tint = Color::White),
                            );
                            Spacer(modifier = Modifier.weight(1.0));
                            let save = save.clone();
                            TextButton(
                                on_click = move || save(),
                                enabled = !busy,
                                content = move || Text(string_resource(Res::string::save()), color = Color::White, style = MaterialTheme::typography().title_medium),
                            );
                        },
                    );
                    // the picture
                    let p = player.clone();
                    let pr = progress.get();
                    let (cropping_now, crop_edit, crop_kept, crop_change) = (bar.get() == Bar::Crop, edit.clone(), kept.clone(), change.clone());
                    let (texting, text_at, text_chosen) = (bar.get() == Bar::Text, playhead.get(), chosen_text.clone());
                    let cut = edit.shown_crop().unwrap_or(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
                    // (a channel made a small picture over the others, touched in the video tools: its frame, to drag)
                    let placing = match lane {
                        Lane::Video(c) if c > 0 && bar.get().of_video() && edit.channels[c].placement.rect != Placement::FULL.rect => Some(c),
                        _ => None,
                    };
                    Box(
                        modifier = Modifier.fill_max_width().weight(1.0),
                        content_alignment = Alignment::Center,
                        content = move || {
                            if let Some(why) = p.error() {
                                Text(string_resource_formatted(Res::string::video_error(), &[&format!("{why:?}")]), color = Color::White, modifier = Modifier.padding(24.dp()));
                                return;
                            }
                            VideoPlayerSurface(Rc::new(p.clone()) as Rc<dyn VideoPlayerState>, modifier = Modifier.fill_max_size().padding_hv(24.dp(), 8.dp()));
                            if let Some(c) = placing {
                                crate::ui::video_place::PlaceFrame(crop_edit.clone(), c, shown.0 * cut.w, shown.1 * cut.h, Modifier.padding_hv(24.dp(), 8.dp()), crop_change.clone());
                            } else if cropping_now {
                                crate::ui::video_crop::CropFrame(
                                    crop_edit.clone(),
                                    crop_kept.clone(),
                                    shown.0,
                                    shown.1,
                                    Modifier.padding_hv(24.dp(), 8.dp()),
                                    crop_change.clone(),
                                );
                            } else {
                                crate::ui::video_text::TextsOver(
                                    crop_edit.clone(),
                                    text_at,
                                    text_chosen.clone(),
                                    texting,
                                    shown.0 * cut.w,
                                    shown.1 * cut.h,
                                    Modifier.padding_hv(24.dp(), 8.dp()),
                                    crop_change.clone(),
                                );
                            }
                            if busy {
                                Column(
                                    horizontal_alignment = Alignment::CenterHorizontally,
                                    content = move || {
                                        CircularProgressIndicator(progress = move || pr);
                                        Text(format!("{:.0} %", pr * 100.0), color = Color::White, modifier = Modifier.padding(8.dp()));
                                    },
                                );
                            }
                        },
                    );
                    if saving.get() == Saving::Failed {
                        Text(string_resource(Res::string::video_save_failed()), color = MaterialTheme::color_scheme().error, modifier = Modifier.padding_hv(16.dp(), 4.dp()));
                    }
                    // play, the times, undo / redo
                    let (p, ph, can_undo, can_redo, ed1, ed2) =
                        (player.clone(), playhead.get(), history.at > 0, history.at + 1 < history.list.len(), edits.clone(), edits.clone());
                    Row(
                        modifier = Modifier.fill_max_width().padding_hv(12.dp(), 4.dp()),
                        vertical_alignment = Alignment::CenterVertically,
                        content = move || {
                            let p = p.clone();
                            IconButton(
                                on_click = move || {
                                    if p.is_playing() { p.pause() } else { p.play() }
                                },
                                content = move || {
                                    crate::ui::tip::TipIcon(
                                        if paused { crate::ui::icons::PlayArrow() } else { crate::ui::icons::Pause() },
                                        Some(string_resource(if paused { Res::string::play() } else { Res::string::pause() })),
                                        tint = Color::White,
                                        modifier = Modifier.size(32.dp()),
                                    )
                                },
                            );
                            Text(
                                format!("{}  |  {}", duration_text(ph as u64), duration_text(total as u64)),
                                color = Color::White,
                                text_align = TextAlign::Center,
                                modifier = Modifier.weight(1.0),
                            );
                            let (e1, e2) = (ed1.clone(), ed2.clone());
                            IconButton(
                                on_click = move || {
                                    if let Some(mut h) = e1.get()
                                        && h.at > 0
                                    {
                                        h.at -= 1;
                                        e1.set(Some(h));
                                    }
                                },
                                enabled = can_undo,
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Undo(), Some(string_resource(Res::string::undo())), tint = Color::White),
                            );
                            IconButton(
                                on_click = move || {
                                    if let Some(mut h) = e2.get()
                                        && h.at + 1 < h.list.len()
                                    {
                                        h.at += 1;
                                        e2.set(Some(h));
                                    }
                                },
                                enabled = can_redo,
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Redo(), Some(string_resource(Res::string::redo())), tint = Color::White),
                            );
                        },
                    );
                    Timeline(
                        edit.clone(),
                        looked.get(),
                        playhead.clone(),
                        scrubbing.clone(),
                        lane,
                        active.clone(),
                        selected.clone(),
                        bar.get().of_sound(),
                        bar.get().of_video() || bar.get().of_sound(),
                        player.clone(),
                        trim.clone(),
                        change.clone(),
                        add.clone(),
                    );
                    Tools(
                        edit.clone(),
                        bar.clone(),
                        selected.clone(),
                        playhead.clone(),
                        change.clone(),
                        kept.clone(),
                        shown,
                        chosen_text.clone(),
                        lane,
                        active.clone(),
                    );
                },
            );
            if let Some(target) = picking.get() {
                let (p, e, c, s) = (picking.clone(), edit.clone(), change.clone(), selected.clone());
                let (act, at) = (active.clone(), playhead.get());
                let items = items.clone();
                crate::ui::glass::GlassSheet(
                    {
                        let p = p.clone();
                        Rc::new(move || p.set(None))
                    },
                    editor = true,
                    content = move || {
                        let (p, e, c, s, act) = (p.clone(), e.clone(), c.clone(), s.clone(), act.clone());
                        Box(
                            modifier = Modifier.fill_max_width().height(480.dp()),
                            content = {
                                let items = items.clone();
                                move || {
                                    let (p, e, c, s, act) = (p.clone(), e.clone(), c.clone(), s.clone(), act.clone());
                                    crate::ui::editor::layers::MediaGrid(
                                        items.clone(),
                                        MediaKind::Video,
                                        Rc::new(move |v: MediaItem| {
                                            let mut n = e.clone();
                                            p.set(None);
                                            if let Some((ch, i)) = n.add_clip_to(target, v.path.clone(), v.duration_ms.max(1) as f32, at) {
                                                act.set(Lane::Video(ch));
                                                s.set(Some(i));
                                                c(n);
                                            }
                                        }),
                                    );
                                }
                            },
                        );
                    },
                );
            }
        },
    );
}

/// The timeline: the channels one under another, scrolling together under the playhead in the middle: the video
/// channels (the top one first) and, with the sound tools, the sound channels under them. The one touched is tall,
/// with its parts' frames; a tap selects a part of it (yellow, with handles at its ends that trim it). Each has a
/// plus at its end that adds to it; with the editor's tools (`adding`) a row adds a channel.
#[kompozable]
fn Timeline(
    edit: VideoEdit,
    frames: Vec<Vec<Option<PathBuf>>>,
    playhead: MutableState<f32>,
    scrubbing: MutableState<bool>,
    lane: Lane,
    active: MutableState<Lane>,
    selected: MutableState<Option<usize>>,
    sounds: bool,
    adding: bool,
    player: CompositionPlayer,
    trim: Trim,
    change: Rc<dyn Fn(VideoEdit)>,
    add: Rc<dyn Fn(Add)>,
) {
    let density = LocalDensity.current();
    let px_per_ms = density.to_px(DP_PER_SECOND.dp()) / 1000.0;
    let width = remember(|| mutable_state_of(1.0f32));
    let total = edit.length();
    // scrolling: the playhead moves, the preview shows its frame (the key frame before it while it moves, the frame
    // itself once it rests)
    let scroll = {
        let (ph, sc, e, p) = (playhead.clone(), scrubbing.clone(), edit.clone(), player.clone());
        move |s: PointerInputScope| {
            let (ph1, sc1, sc2, sc3, e1, p1, p2, p3, p4) = (ph.clone(), sc.clone(), sc.clone(), sc.clone(), e.clone(), p.clone(), p.clone(), p.clone(), p.clone());
            async move {
                s.detect_horizontal_drag_gestures(move |_, dx: f32| {
                    let t = (ph1.get() - dx / px_per_ms).clamp(0.0, e1.length());
                    ph1.set(t);
                    p1.seek_to_millis(t as i64);
                })
                .on_drag_start(move |_| {
                    sc1.set(true);
                    p2.pause();
                    p2.set_scrubbing_mode_enabled(true);
                })
                .on_drag_end(move || {
                    p3.set_scrubbing_mode_enabled(false);
                    sc2.set(false);
                })
                .on_drag_cancel(move || {
                    p4.set_scrubbing_mode_enabled(false);
                    sc3.set(false);
                })
                .await
            }
        }
    };
    let w = width.clone();
    let offset = width.get() / 2.0 - playhead.get() * px_per_ms;
    let mut rows: Vec<Lane> = (0..edit.channels.len()).rev().map(Lane::Video).collect();
    if sounds {
        rows.extend((0..edit.sounds.len()).map(Lane::Sound));
    }
    // (the row that adds a channel: with the editor's video and sound tools)
    let can_add = adding && if sounds { edit.sounds.len() < MAX_CHANNELS } else { edit.channels.len() < MAX_CHANNELS };
    const GAP: f32 = 3.0;
    const ADD: f32 = 26.0;
    let height = 16.0
        + rows.iter().map(|r| if *r == lane { TALL } else { THIN } + GAP).sum::<f32>()
        + if can_add { ADD + GAP } else { 0.0 };
    Box(
        modifier = Modifier
            .fill_max_width()
            .height(height.dp())
            .clip_to_bounds()
            .on_size_changed(move |s: IntSize| w.set(s.width as f32))
            .pointer_input(("timeline", total.to_bits()), scroll),
        content = move || {
            let (edit, frames, rows) = (edit.clone(), frames.clone(), rows.clone());
            let (active, selected, trim, change, add) = (active.clone(), selected.clone(), trim.clone(), change.clone(), add.clone());
            Column(
                modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
                vertical_arrangement = Arrangement::spaced_by(GAP.dp()),
                content = move || {
                    // (a new video channel goes over the others: its row is above them; a new sound's under)
                    if can_add && !sounds {
                        AddRow(false, add.clone());
                    }
                    for row in rows.iter().copied() {
                        LaneRow(edit.clone(), row, row == lane, !sounds || matches!(row, Lane::Sound(_)), frames.clone(), offset, playhead.get(), active.clone(), selected.clone(), trim.clone(), change.clone(), add.clone());
                    }
                    if can_add && sounds {
                        AddRow(true, add.clone());
                    }
                },
            );
            // the playhead
            Box(modifier = Modifier.align(Alignment::Center).width(2.dp()).fill_max_height().background(Color::White));
        },
    );
}

/// The row that adds a channel: a video put over the others, or a sound.
#[kompozable]
fn AddRow(sound: bool, add: Rc<dyn Fn(Add)>) {
    Box(
        modifier = Modifier.fill_max_width().height(26.dp()).padding_hv(8.dp(), 0.dp()),
        content_alignment = Alignment::CenterStart,
        content = move || {
            let add = add.clone();
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(50.dp()))
                    .background(Color::from_argb(0xFF2A2A2A))
                    .clickable(on_click = move || add(if sound { Add::Sound(None) } else { Add::Video(None) }))
                    .padding_hv(10.dp(), 3.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    VectorIcon(crate::ui::icons::Add(), None, modifier = Modifier.size(16.dp()), tint = Color::White);
                    Text(
                        string_resource(Res::string::video_add_channel()),
                        color = Color::White,
                        style = MaterialTheme::typography().label_medium,
                        modifier = Modifier.padding_sides(start = 4.dp()),
                    );
                },
            );
        },
    );
}

/// A channel's name: "Video 2", "Sound 1".
#[kompozable]
fn lane_name(lane: Lane) -> String {
    match lane {
        Lane::Video(c) => string_resource_formatted(Res::string::video_channel_video(), &[&(c + 1).to_string()]),
        Lane::Sound(c) => string_resource_formatted(Res::string::video_channel_sound(), &[&(c + 1).to_string()]),
    }
}

/// A channel on the timeline, its parts where they are in time (`offset`: where the edit's start is, px). The one
/// touched (`on`) is tall: its parts' frames, a tap selecting one, the selected one's trim handles, and (a channel
/// over the first, or a sound) a drag moving the selected part in time, a long press and a drag any other; a video
/// let go near another part's end, the edit's start or the playhead goes to it. Another is a thin strip, a tap on which
/// makes it the one touched. A plus at its end adds to it (`plus`: not a video's among the sound tools).
#[kompozable]
fn LaneRow(
    edit: VideoEdit,
    lane: Lane,
    on: bool,
    plus: bool,
    frames: Vec<Vec<Option<PathBuf>>>,
    offset: f32,
    playhead: f32,
    active: MutableState<Lane>,
    selected: MutableState<Option<usize>>,
    trim: Trim,
    change: Rc<dyn Fn(VideoEdit)>,
    add: Rc<dyn Fn(Add)>,
) {
    let density = LocalDensity.current();
    let px_per_ms = density.to_px(DP_PER_SECOND.dp()) / 1000.0;
    let handle_px = density.to_px(16.dp());
    let tall = if on { TALL } else { THIN };
    let total = edit.length();
    // (a part held and dragged in time: where it is now, the edit changed once it is let go)
    let moving = remember_keyed((lane, on), || mutable_state_of(None::<(usize, f32)>));
    // each part: where it starts and how long it is (ms)
    let spans: Vec<(f32, f32)> = match lane {
        Lane::Video(c) => edit.channels[c].segments.iter().map(|s| (s.start, s.length())).collect(),
        Lane::Sound(c) => edit.sounds[c].parts.iter().map(|p| (p.start, p.end(total) - p.start)).collect(),
    };
    let end = spans.iter().map(|(s, l)| s + l).fold(0.0, f32::max);
    let mut m = Modifier.fill_max_width().height(tall.dp());
    if !on {
        let (a, s) = (active.clone(), selected.clone());
        m = m.clickable(on_click = move || {
            a.set(lane);
            s.set(None);
        });
    }
    let name = lane_name(lane);
    Box(
        modifier = m,
        content = move || {
            for (i, (start, length)) in spans.iter().copied().enumerate() {
                let start = moving.get().filter(|(j, _)| *j == i).map_or(start, |(_, at)| at);
                let x = offset + start * px_per_ms;
                let picked = on && selected.get() == Some(i);
                let shape = RoundedCornerShape(if on { 6.dp() } else { 4.dp() });
                let mut part = Modifier
                    .align(Alignment::CenterStart)
                    .graphics_layer(translation_x = x)
                    .width((length / 1000.0 * DP_PER_SECOND).dp())
                    .height((if on { TALL } else { THIN - 4.0 }).dp())
                    .padding_hv(1.dp(), 0.dp())
                    .clip(shape.clone());
                if picked {
                    part = part.border(2.dp(), ACCENT, std::sync::Arc::new(shape.clone()));
                }
                if on {
                    // (a part of the first channel lies where the ones before it end: it is moved by "earlier" and
                    // "later"; the others are held and dragged)
                    if lane != Lane::Video(0) {
                        let (mv, e, c) = (moving.clone(), edit.clone(), change.clone());
                        let begun = spans[i].0;
                        // (within this of an end, a video goes to it)
                        let near = density.to_px(10.dp()) / px_per_ms;
                        part = part.pointer_input(("move", i, picked, begun.to_bits(), playhead.to_bits()), move |s: PointerInputScope| {
                            let (m1, m2, m3, e, c) = (mv.clone(), mv.clone(), mv.clone(), e.clone(), c.clone());
                            let e1 = e.clone();
                            // (held: where the finger has taken it; shown: that, caught by an end near it)
                            let held = Rc::new(Cell::new(begun));
                            let h2 = held.clone();
                            let dragged = move |dx: f32| {
                                held.set((held.get() + dx / px_per_ms).max(0.0));
                                let at = match lane {
                                    Lane::Video(ch) => e1.snapped(ch, i, held.get(), near, playhead),
                                    Lane::Sound(_) => held.get(),
                                };
                                m1.set(Some((i, at)));
                            };
                            let dropped = move || {
                                h2.set(begun);
                                if let Some((_, at)) = m2.get() {
                                    let mut n = e.clone();
                                    match lane {
                                        Lane::Video(ch) => n.move_to(ch, i, at),
                                        Lane::Sound(ch) => n.move_sound_to(ch, i, at),
                                    }
                                    m2.set(None);
                                    c(n);
                                }
                            };
                            async move {
                                if picked {
                                    s.detect_horizontal_drag_gestures(move |_, dx: f32| dragged(dx)).on_drag_end(dropped).on_drag_cancel(move || m3.set(None)).await
                                } else {
                                    s.detect_drag_gestures_after_long_press(move |ch: &kompoz::ui::input::PointerInputChange, delta: Offset| {
                                        ch.consume();
                                        dragged(delta.x);
                                    })
                                    .on_drag_end(dropped)
                                    .on_drag_cancel(move || m3.set(None))
                                    .await
                                }
                            }
                        });
                    }
                    let sel = selected.clone();
                    part = part.clickable(on_click = move || sel.set(if sel.get() == Some(i) { None } else { Some(i) }));
                }
                match lane {
                    Lane::Video(c) => {
                        let seg = edit.channels[c].segments[i];
                        Part(seg, edit.clip_length(seg.clip), if on { frames.get(seg.clip).cloned().unwrap_or_default() } else { Vec::new() }, on, part);
                    }
                    Lane::Sound(c) => {
                        let file = edit.sounds[c].parts[i].path.rsplit('/').next().unwrap_or("").to_string();
                        Box(
                            modifier = part.background(Color::from_argb(if on { 0xFF2E5E57 } else { 0xFF24443F })),
                            content_alignment = Alignment::CenterStart,
                            content = move || {
                                if on {
                                    Text(file.clone(), color = Color::White, max_lines = 1, style = MaterialTheme::typography().label_small, modifier = Modifier.padding_hv(6.dp(), 0.dp()));
                                }
                            },
                        );
                    }
                }
            }
            // the plus at its end: another video, or another sound, in this channel
            let (adds, what) = (add.clone(), match lane {
                Lane::Video(c) => Add::Video(Some(c)),
                Lane::Sound(c) => Add::Sound(Some(c)),
            });
            let size = if on { 28.0 } else { THIN - 4.0 };
            if plus {
                Box(
                    modifier = Modifier
                        .align(Alignment::CenterStart)
                        .graphics_layer(translation_x = offset + end * px_per_ms + handle_px + density.to_px(6.dp()))
                        .size(size.dp())
                        .clip(CircleShape)
                        .background(Color::from_argb(0xFF3A3A3A))
                        .clickable(on_click = move || adds(what)),
                    content_alignment = Alignment::Center,
                    content = move || {
                        let tip = string_resource(if matches!(lane, Lane::Sound(_)) { Res::string::video_add_sound() } else { Res::string::video_add_clip() });
                        crate::ui::tip::TipIcon(crate::ui::icons::Add(), Some(tip), tint = Color::White, modifier = Modifier.size((size - 8.0).dp()));
                    },
                );
            }
            // the selected part's trim handles, at its ends (a video's: a sound is whole)
            if let (true, Lane::Video(ch), Some(i)) = (on, lane, selected.get().filter(|i| *i < spans.len())) {
                let seg = edit.channels[ch].segments[i];
                let x0 = offset + seg.start * px_per_ms;
                let x1 = x0 + seg.length() * px_per_ms;
                for (end, x) in [(false, x0 - handle_px), (true, x1)] {
                    let (e, c, t) = (edit.clone(), change.clone(), trim.clone());
                    Box(
                        modifier = Modifier
                            .align(Alignment::CenterStart)
                            .graphics_layer(translation_x = x)
                            .width(16.dp())
                            .height(TALL.dp())
                            .clip(RoundedCornerShape(4.dp()))
                            .background(ACCENT)
                            .pointer_input(("handle", ch, i, end, seg.source_in.to_bits(), seg.source_out.to_bits()), move |s: PointerInputScope| {
                                let (e, c, t1, t2, t3) = (e.clone(), c.clone(), t.clone(), t.clone(), t.clone());
                                let moved = Rc::new(RefCell::new(None::<VideoEdit>));
                                let (m1, m2, m3) = (moved.clone(), moved.clone(), moved.clone());
                                async move {
                                    s.detect_horizontal_drag_gestures(move |_, dx: f32| {
                                        let mut next = m1.borrow_mut().take().unwrap_or_else(|| e.clone());
                                        let s = next.channels[ch].segments[i];
                                        let d = dx / px_per_ms * s.speed;
                                        if end {
                                            next.set_out_of(ch, i, s.source_out + d)
                                        } else {
                                            next.set_in_of(ch, i, s.source_in + d)
                                        }
                                        // (the frame at the end dragged: the last one the part keeps, at its out)
                                        let s = next.channels[ch].segments[i];
                                        t1(Some((ch, i, if end { (s.source_out - 40.0).max(s.source_in) } else { s.source_in })));
                                        *m1.borrow_mut() = Some(next);
                                    })
                                    .on_drag_end(move || {
                                        t2(None);
                                        if let Some(n) = m2.borrow_mut().take() {
                                            c(n);
                                        }
                                    })
                                    .on_drag_cancel(move || {
                                        t3(None);
                                        m3.borrow_mut().take();
                                    })
                                    .await
                                }
                            }),
                        content = || {},
                    );
                }
            }
            // its name, at the left edge
            Text(
                name.clone(),
                color = Color::White,
                style = MaterialTheme::typography().label_small,
                modifier = Modifier.align(Alignment::CenterStart).padding_sides(start = 4.dp()).background(Color::Black.copy(alpha = 0.6)).padding_hv(4.dp(), 1.dp()),
            );
        },
    );
}

/// A video part on the timeline: its frames where its channel is the one touched (`tall`), else a plain strip; its
/// speed when not 1×.
#[kompozable]
fn Part(seg: Segment, source_len: f32, frames: Vec<Option<PathBuf>>, tall: bool, modifier: Modifier) {
    // (the timeline's scale exactly: the handles and the playhead are placed by the same reckoning)
    let width_dp = seg.length() / 1000.0 * DP_PER_SECOND;
    let tiles = ((width_dp / TILE_DP).ceil() as usize).max(1);
    Box(
        modifier = modifier.background(Color::from_argb(if tall { 0xFF2A2A2A } else { 0xFF4A4A4A })),
        content = move || {
            if !tall {
                return;
            }
            let frames = frames.clone();
            Row(
                modifier = Modifier.fill_max_size(),
                content = move || {
                    for k in 0..tiles {
                        // the frame of the source time this tile is at
                        let source = seg.source_in + (k as f32 + 0.5) / tiles as f32 * (seg.source_out - seg.source_in);
                        let fi = ((source / source_len.max(1.0)) * FRAMES as f32).floor().clamp(0.0, (FRAMES - 1) as f32) as usize;
                        let f = frames.get(fi).cloned().flatten();
                        Box(
                            modifier = Modifier.weight(1.0).fill_max_height().background(Color::from_argb(0xFF2A2A2A)),
                            content = move || {
                                if let Some(path) = f.clone() {
                                    AsyncImage(path.to_string_lossy().to_string(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
                                }
                            },
                        );
                    }
                },
            );
            if seg.speed != 1.0 {
                Text(
                    format!("{}×", seg.speed),
                    color = Color::White,
                    style = MaterialTheme::typography().label_small,
                    modifier = Modifier.align(Alignment::BottomStart).padding(4.dp()).background(Color::Black.copy(alpha = 0.5)).padding_hv(4.dp(), 1.dp()),
                );
            }
        },
    );
}

/// A tile of a tool row.
fn tile(this: &mut LazyListScope, icon: fn() -> ImageVector, label: StringResource, selected: bool, enabled: bool, on_click: Rc<dyn Fn()>) {
    kompoz::named_args!(this.item(content = move || {
        kompoz::named_args!(ToolTile(icon(), string_resource(label.clone()), Color::White, on_click.clone(), selected = selected, enabled = enabled));
    }));
}

/// The tool bar under the timeline: the main tools; the editor's menu (back, video, sound); the video tools (back,
/// split, speed, full screen, earlier, later, delete) and the sound tools (back, sound on or loop, fade in, fade out,
/// earlier, later, delete), acting on the touched channel's selected part, else the one under the playhead; over the
/// sound tools the touched channel's level.
#[kompozable]
fn Tools(
    edit: VideoEdit,
    bar: MutableState<Bar>,
    selected: MutableState<Option<usize>>,
    playhead: MutableState<f32>,
    change: Rc<dyn Fn(VideoEdit)>,
    kept: MutableState<crate::ui::video_crop::Kept>,
    shown: (f32, f32),
    chosen_text: MutableState<Option<usize>>,
    lane: Lane,
    active: MutableState<Lane>,
) {
    // the part the tools act on: the touched channel's selected one, else the one under the playhead
    let at = playhead.get();
    let target: Option<usize> = match lane {
        Lane::Video(c) => selected.get().filter(|i| *i < edit.channels[c].segments.len()).or_else(|| edit.part_at(c, at)),
        Lane::Sound(c) => selected.get().filter(|i| *i < edit.sounds[c].parts.len()).or_else(|| edit.sound_at(c, at)),
    };
    let seg: Option<Segment> = match (lane, target) {
        (Lane::Video(c), Some(i)) => Some(edit.channels[c].segments[i]),
        _ => None,
    };
    let mode = bar.get();
    Column(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()).padding_sides(top = 8.dp(), bottom = 12.dp()),
        content = move || {
            if let (Bar::Speed, Lane::Video(ch), Some(target), Some(seg)) = (mode, lane, target, seg) {
                let (e, c) = (edit.clone(), change.clone());
                TileRow(Rc::new(move |this: &mut LazyListScope| {
                    for sp in SPEEDS {
                        let (e, c) = (e.clone(), c.clone());
                        this.item(content = move || {
                            let (e, c) = (e.clone(), c.clone());
                            ToolTile(
                                crate::ui::icons::Speed(),
                                format!("{sp}×"),
                                Color::White,
                                Rc::new(move || {
                                    let mut n = e.clone();
                                    n.channels[ch].segments[target].speed = sp;
                                    n.settle(ch);
                                    c(n);
                                }),
                                selected = seg.speed == sp,
                            );
                        });
                    }
                }));
            }
            // the touched channel's level, with the sound tools
            if mode.of_sound() {
                let (e, c) = (edit.clone(), change.clone());
                let level = match lane {
                    Lane::Video(ch) => edit.channels[ch].level,
                    Lane::Sound(ch) => edit.sounds[ch].level,
                };
                let live = remember_keyed((lane, level.to_bits()), || mutable_state_of(level));
                let (l1, l2) = (live.clone(), live.clone());
                Text(format!("{}  {} %", lane_name(lane), (live.get() * 100.0).round()), color = Color::White, modifier = Modifier.padding_hv(24.dp(), 0.dp()));
                ValueSlider(
                    live.get(),
                    on_value_change = move |v| l1.set(v),
                    value_range = 0.0..=2.0,
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        let v = (l2.get() * 20.0).round() / 20.0;
                        match lane {
                            Lane::Video(ch) => n.channels[ch].level = v,
                            Lane::Sound(ch) => n.sounds[ch].level = v,
                        }
                        c(n);
                    })),
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
            }
            // a part's fade in or out
            if let (Bar::FadeIn | Bar::FadeOut, Some(i)) = (mode, target) {
                let coming = mode == Bar::FadeIn;
                let (e, c) = (edit.clone(), change.clone());
                let (fade_in, fade_out, length) = match lane {
                    Lane::Video(ch) => {
                        let s = edit.channels[ch].segments[i];
                        (s.fade_in, s.fade_out, s.length())
                    }
                    Lane::Sound(ch) => {
                        let p = &edit.sounds[ch].parts[i];
                        (p.fade_in, p.fade_out, p.length().unwrap_or(FADE_MS))
                    }
                };
                let value = if coming { fade_in } else { fade_out };
                // (the two together no longer than the part)
                let most = (length - if coming { fade_out } else { fade_in }).clamp(0.0, FADE_MS);
                let live = remember_keyed((lane, i, coming, value.to_bits()), || mutable_state_of(value));
                let (l1, l2) = (live.clone(), live.clone());
                Text(
                    format!("{}  {:.1} s", string_resource(if coming { Res::string::video_fade_in() } else { Res::string::video_fade_out() }), live.get() / 1000.0),
                    color = Color::White,
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
                ValueSlider(
                    live.get().min(most),
                    on_value_change = move |v| l1.set(v),
                    value_range = 0.0..=most.max(1.0),
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        let v = (l2.get() / 100.0).round() * 100.0;
                        match lane {
                            Lane::Video(ch) => {
                                let s = &mut n.channels[ch].segments[i];
                                if coming { s.fade_in = v } else { s.fade_out = v }
                            }
                            Lane::Sound(ch) => {
                                let p = &mut n.sounds[ch].parts[i];
                                if coming { p.fade_in = v } else { p.fade_out = v }
                            }
                        }
                        c(n);
                    })),
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
            }
            if let Bar::Adjust(tool) = mode {
                let (e, c) = (edit.clone(), change.clone());
                let value = edit.look().adjust.get(tool);
                let live = remember_keyed((tool, value.to_bits()), || mutable_state_of(value));
                let (l1, l2) = (live.clone(), live.clone());
                Text(
                    format!("{}  {:+.0}", string_resource(crate::ui::editor::adjust::label(tool)), live.get() * 100.0),
                    color = Color::White,
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
                ValueSlider(
                    live.get(),
                    on_value_change = move |v| l1.set(v),
                    value_range = -1.0..=1.0,
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        let v = l2.get();
                        n.set_look(|l| l.adjust = l.adjust.with(tool, v));
                        c(n);
                    })),
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
            }
            if mode == Bar::Crop {
                Box(
                    modifier = Modifier.padding_hv(16.dp(), 4.dp()),
                    content = {
                        let (e, k, c) = (edit.clone(), kept.clone(), change.clone());
                        move || crate::ui::video_crop::CropRatios(e.clone(), k.clone(), shown.0, shown.1, c.clone())
                    },
                );
            }
            let text = chosen_text.get().filter(|i| *i < edit.texts.len());
            if let (Bar::Text, Some(i)) = (mode, text) {
                crate::ui::video_text::TextTools(edit.clone(), i, change.clone());
            }
            if mode == Bar::Filters && edit.look().filter.is_some() {
                let (e, c) = (edit.clone(), change.clone());
                let live = remember_keyed(edit.look().filter_strength.to_bits(), || mutable_state_of(edit.look().filter_strength));
                let (l1, l2) = (live.clone(), live.clone());
                Text(format!("{}  {:.0} %", string_resource(Res::string::strength()), live.get() * 100.0), color = Color::White, modifier = Modifier.padding_hv(24.dp(), 0.dp()));
                ValueSlider(
                    live.get(),
                    on_value_change = move |v| l1.set(v),
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        let v = l2.get();
                        n.set_look(|l| l.filter_strength = v);
                        c(n);
                    })),
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
                );
            }
            let (e, c, b, s, ph) = (edit.clone(), change.clone(), bar.clone(), selected.clone(), playhead.clone());
            TileRow(Rc::new(move |this: &mut LazyListScope| {
                // the light and colour tools
                if let Bar::Adjust(_) = mode {
                    let b0 = b.clone();
                    this.item(content = move || {
                        let b = b0.clone();
                        ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                    });
                    for t in VIDEO_TOOLS {
                        let (b, e) = (b.clone(), e.clone());
                        this.item(content = move || {
                            let b = b.clone();
                            ToolTile(
                                crate::ui::editor::adjust::icon(t),
                                string_resource(crate::ui::editor::adjust::label(t)),
                                Color::White,
                                Rc::new(move || b.set(Bar::Adjust(t))),
                                selected = mode == Bar::Adjust(t),
                                marked = e.look().adjust.get(t) != 0.0,
                            );
                        });
                    }
                    return;
                }
                // the texts: the chosen one's words, colour and size are above
                if mode == Bar::Text {
                    let b0 = b.clone();
                    this.item(content = move || {
                        let b = b0.clone();
                        ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                    });
                    let (e0, c0, ph0, ch0) = (e.clone(), c.clone(), ph.clone(), chosen_text.clone());
                    this.item(content = move || {
                        let (e, c, ph, ch) = (e0.clone(), c0.clone(), ph0.clone(), ch0.clone());
                        ToolTile(
                            crate::ui::icons::Add(),
                            string_resource(Res::string::layer_text()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                let i = n.add_text(string_resource(Res::string::layer_text()), ph.get());
                                ch.set(Some(i));
                                c(n);
                            }),
                        );
                    });
                    let Some(i) = text else { return };
                    let t = e.texts[i].clone();
                    // (each tile: its icon, its name, whether it is on, what it does to the text)
                    type Does = fn(&mut sergi_edit::video::VideoText, f32);
                    let tiles: [(fn() -> ImageVector, StringResource, bool, Does); 4] = [
                        (|| crate::ui::icons::FormatBold(), Res::string::layer_bold(), t.bold, |t, _| t.bold = !t.bold),
                        (|| crate::ui::icons::FormatColorFill(), Res::string::layer_plate(), t.plate.is_some(), |t, _| {
                            t.plate = if t.plate.is_some() { None } else { Some(0x99000000) }
                        }),
                        (|| crate::ui::icons::FirstPage(), Res::string::video_text_from(), false, |t, at| {
                            t.from = at;
                            if t.to <= at {
                                t.to = at + sergi_edit::video::TEXT_LENGTH;
                            }
                        }),
                        (|| crate::ui::icons::LastPage(), Res::string::video_text_to(), false, |t, at| {
                            if at > t.from {
                                t.to = at;
                            }
                        }),
                    ];
                    for (icon, label, on, does) in tiles {
                        let (e, c, ph) = (e.clone(), c.clone(), ph.clone());
                        this.item(content = move || {
                            let (e, c, ph) = (e.clone(), c.clone(), ph.clone());
                            ToolTile(
                                icon(),
                                string_resource(label.clone()),
                                Color::White,
                                Rc::new(move || {
                                    let mut n = e.clone();
                                    does(&mut n.texts[i], ph.get());
                                    c(n);
                                }),
                                selected = on,
                            );
                        });
                    }
                    let (e0, c0, ch0) = (e.clone(), c.clone(), chosen_text.clone());
                    this.item(content = move || {
                        let (e, c, ch) = (e0.clone(), c0.clone(), ch0.clone());
                        ToolTile(
                            crate::ui::icons::Delete(),
                            string_resource(Res::string::layer_delete()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                n.texts.remove(i);
                                ch.set(None);
                                c(n);
                            }),
                        );
                    });
                    return;
                }
                // the crop: its ratios are above
                if mode == Bar::Crop {
                    let b0 = b.clone();
                    this.item(content = move || {
                        let b = b0.clone();
                        ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                    });
                    let (e0, c0) = (e.clone(), c.clone());
                    this.item(content = move || {
                        let (e, c) = (e0.clone(), c0.clone());
                        ToolTile(
                            crate::ui::icons::Refresh(),
                            string_resource(Res::string::reset()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                n.set_frame(|l| l.crop = None);
                                c(n);
                            }),
                        );
                    });
                    return;
                }
                // the filters
                if mode == Bar::Filters {
                    let b0 = b.clone();
                    this.item(content = move || {
                        let b = b0.clone();
                        ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                    });
                    let mut all: Vec<Option<sergi_edit::Filter>> = vec![None];
                    all.extend(sergi_edit::Filter::ALL.iter().copied().map(Some));
                    for f in all {
                        let (e, c) = (e.clone(), c.clone());
                        this.item(content = move || {
                            let (e2, c) = (e.clone(), c.clone());
                            ToolTile(
                                crate::ui::icons::Palette(),
                                string_resource(crate::ui::editor::filters::label(f)),
                                Color::White,
                                Rc::new(move || {
                                    let mut n = e2.clone();
                                    n.set_look(|l| {
                                        l.filter = f;
                                        l.filter_strength = 1.0;
                                    });
                                    c(n);
                                }),
                                selected = e.look().filter == f,
                            );
                        });
                    }
                    return;
                }
                if mode == Bar::Main {
                    let b = b.clone();
                    this.item(content = move || {
                        let b = b.clone();
                        ToolTile(crate::ui::icons::ContentCut(), string_resource(Res::string::video_tool_edit()), Color::White, Rc::new(move || b.set(Bar::Edit)));
                    });
                    let (ba, ea) = (b.clone(), e.clone());
                    this.item(content = move || {
                        let b = ba.clone();
                        let plain = ea.look().adjust.per_pixel();
                        ToolTile(
                            crate::ui::icons::Tune(),
                            string_resource(Res::string::tab_adjust()),
                            Color::White,
                            Rc::new(move || b.set(Bar::Adjust(sergi_edit::Tool::Exposure))),
                            marked = !plain.is_identity(),
                        );
                    });
                    let (bf, ef) = (b.clone(), e.clone());
                    this.item(content = move || {
                        let b = bf.clone();
                        ToolTile(
                            crate::ui::icons::Palette(),
                            string_resource(Res::string::tab_filters()),
                            Color::White,
                            Rc::new(move || b.set(Bar::Filters)),
                            marked = ef.look().filter.is_some(),
                        );
                    });
                    let (bt, et) = (b.clone(), e.clone());
                    this.item(content = move || {
                        let b = bt.clone();
                        ToolTile(
                            crate::ui::icons::TextFields(),
                            string_resource(Res::string::layer_text()),
                            Color::White,
                            Rc::new(move || b.set(Bar::Text)),
                            marked = !et.texts.is_empty(),
                        );
                    });
                    let (bc, ec) = (b.clone(), e.clone());
                    this.item(content = move || {
                        let b = bc.clone();
                        ToolTile(
                            crate::ui::icons::Crop(),
                            string_resource(Res::string::tab_crop()),
                            Color::White,
                            Rc::new(move || b.set(Bar::Crop)),
                            marked = ec.shown_crop().is_some(),
                        );
                    });
                    let (e1, c1, k1) = (e.clone(), c.clone(), kept.clone());
                    this.item(content = move || {
                        let (e, c, k) = (e1.clone(), c1.clone(), k1.clone());
                        let turned = e.look().quarter_turns != 0;
                        ToolTile(
                            crate::ui::icons::Rotate90DegreesCcw(),
                            string_resource(Res::string::rotate()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                n.turn();
                                // (a ratio kept would be the other way round now)
                                k.set((crate::ui::editor::crop::Ratio::Free, None));
                                c(n);
                            }),
                            marked = turned,
                        );
                    });
                    return;
                }
                // (a tool's doing: the edit changed by it, kept if it says so)
                let act = {
                    let (e, c) = (e.clone(), c.clone());
                    move |f: Rc<dyn Fn(&mut VideoEdit) -> bool>| -> Rc<dyn Fn()> {
                        let (e, c) = (e.clone(), c.clone());
                        Rc::new(move || {
                            let mut n = e.clone();
                            if f(&mut n) {
                                c(n);
                            }
                        })
                    }
                };
                let go = |to: Bar| -> Rc<dyn Fn()> {
                    let b = b.clone();
                    Rc::new(move || b.set(to))
                };
                // the editor's menu: back, video, sound
                if mode == Bar::Edit {
                    tile(this, crate::ui::icons::ArrowBack, Res::string::back(), false, true, go(Bar::Main));
                    tile(this, crate::ui::icons::VideoLibrary, Res::string::video_section(), false, true, go(Bar::Video));
                    tile(this, crate::ui::icons::MusicNote, Res::string::video_sound_section(), false, true, go(Bar::Sound));
                    return;
                }
                tile(this, crate::ui::icons::ArrowBack, Res::string::back(), false, true, go(Bar::Edit));
                // earlier, later, delete: the same in both, of the touched channel's part
                let moves = |this: &mut LazyListScope| {
                    let count = match lane {
                        Lane::Video(ch) => e.channels[ch].segments.len(),
                        Lane::Sound(ch) => e.sounds[ch].parts.len(),
                    };
                    for (by, icon, label) in [
                        (-1isize, crate::ui::icons::ArrowLeft as fn() -> ImageVector, Res::string::video_earlier()),
                        (1, crate::ui::icons::ArrowRight, Res::string::video_later()),
                    ] {
                        let to = target.map(|i| i as isize + by).filter(|j| *j >= 0 && (*j as usize) < count);
                        let s = s.clone();
                        tile(this, icon, label, false, to.is_some(), act(Rc::new(move |n: &mut VideoEdit| {
                            let (Some(i), Some(j)) = (target, to) else { return false };
                            let moved = match lane {
                                Lane::Video(ch) => n.move_in(ch, i, by),
                                Lane::Sound(ch) => n.move_sound(ch, i, by),
                            };
                            if moved {
                                s.set(Some(j as usize));
                            }
                            moved
                        })));
                    }
                    // (the first channel keeps a part)
                    let can = target.is_some() && (lane != Lane::Video(0) || count > 1);
                    let (s, a) = (s.clone(), active.clone());
                    tile(this, crate::ui::icons::Delete, Res::string::delete(), false, can, act(Rc::new(move |n: &mut VideoEdit| {
                        let Some(i) = target else { return false };
                        let gone = match lane {
                            Lane::Video(ch) => n.delete_in(ch, i),
                            Lane::Sound(ch) => n.delete_sound(ch, i),
                        };
                        if gone {
                            s.set(None);
                            // (its channel gone with its last part: the first one touched)
                            let left = match lane {
                                Lane::Video(ch) => ch < n.channels.len(),
                                Lane::Sound(ch) => ch < n.sounds.len(),
                            };
                            if !left {
                                a.set(Lane::Video(0));
                            }
                        }
                        gone
                    })));
                };
                if mode.of_sound() {
                    match lane {
                        Lane::Video(ch) => {
                            let muted = e.channels[ch].mute;
                            tile(
                                this,
                                if muted { crate::ui::icons::VolumeOff } else { crate::ui::icons::VolumeUp },
                                if muted { Res::string::sound_off() } else { Res::string::sound_on() },
                                muted,
                                true,
                                act(Rc::new(move |n: &mut VideoEdit| {
                                    n.channels[ch].mute = !n.channels[ch].mute;
                                    true
                                })),
                            );
                        }
                        Lane::Sound(ch) => {
                            tile(this, crate::ui::icons::Repeat, Res::string::video_loop(), e.sounds[ch].looped, true, act(Rc::new(move |n: &mut VideoEdit| {
                                n.sounds[ch].looped = !n.sounds[ch].looped;
                                true
                            })));
                        }
                    }
                    for (to, icon, label) in [
                        (Bar::FadeIn, crate::ui::icons::VerticalAlignTop as fn() -> ImageVector, Res::string::video_fade_in()),
                        (Bar::FadeOut, crate::ui::icons::VerticalAlignBottom, Res::string::video_fade_out()),
                    ] {
                        tile(this, icon, label, mode == to, target.is_some(), go(if mode == to { Bar::Sound } else { to }));
                    }
                    moves(this);
                    return;
                }
                // the video tools
                let Lane::Video(ch) = lane else { return };
                let (s1, ph1) = (s.clone(), ph.clone());
                tile(this, crate::ui::icons::ContentCut, Res::string::video_split(), false, target.is_some(), act(Rc::new(move |n: &mut VideoEdit| {
                    let cut = n.split_in(ch, ph1.get());
                    if cut.is_some() {
                        s1.set(cut);
                    }
                    cut.is_some()
                })));
                tile(this, crate::ui::icons::Speed, Res::string::video_speed(), mode == Bar::Speed, target.is_some(), go(if mode == Bar::Speed { Bar::Video } else { Bar::Speed }));
                // (a channel over the others: the whole picture, or a small one in the corner)
                if ch > 0 {
                    let full = e.channels[ch].placement.rect == Placement::FULL.rect;
                    tile(this, crate::ui::icons::Fullscreen, Res::string::video_full(), full, true, act(Rc::new(move |n: &mut VideoEdit| {
                        let p = &mut n.channels[ch].placement;
                        p.rect = if p.rect == Placement::FULL.rect { Placement::CORNER.rect } else { Placement::FULL.rect };
                        true
                    })));
                }
                moves(this);
            }));
        },
    );
}

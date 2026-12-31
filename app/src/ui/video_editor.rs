//! The video editor (Plan 7): the video over a timeline of its frames that scrolls under a fixed playhead, its
//! parts (split, deleted, trimmed by their yellow handles, each with its speed and volume), turn and mute; undo and
//! redo. "Save" writes a copy next to the video: without re-encoding when only cut, turned and muted (the platform's
//! `edit_video`), else re-encoded by Media3 Transformer (`export_video`). The original is untouched.
//!
//! The preview is the player's mpv, playing the parts one after another at their speed and volume (opening another
//! clip's file where a part of it comes), and a second mpv for the music under them.

use crate::Res;
use crate::platform::bridge;
use crate::player::Player;
use crate::ui::editor::tiles::{ACCENT, TileRow, ToolTile};
use crate::ui::labels::duration_text;
use crate::ui::player::VideoSurface;
use sergi_edit::video::{SPEEDS, Segment, VideoEdit};
use sergi_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::input::PointerInputScope;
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

/// The tool bar: the main tools, or the editor's (and its speed or volume row).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bar {
    Main,
    Edit,
    Speed,
    Volume,
    Adjust(sergi_edit::Tool),
    Filters,
    Crop,
    Text,
    Music,
}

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

/// The edit's colour table as an mpv shader for the preview (a new name each time: mpv reads a file once), or none.
fn write_shader(e: &VideoEdit) -> Option<String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    if !e.has_color() {
        return None;
    }
    let dir = bridge().cache_dir().join("looks");
    let _ = std::fs::create_dir_all(&dir);
    let n = N.fetch_add(1, Ordering::Relaxed);
    if n > 0 {
        let _ = std::fs::remove_file(dir.join(format!("look-{}.glsl", n - 1)));
    }
    let path = dir.join(format!("look-{n}.glsl"));
    std::fs::write(&path, e.color_shader()).ok()?;
    Some(path.to_string_lossy().into_owned())
}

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
    let player: Option<Rc<Player>> = remember_keyed(item.id, || match Player::new() {
        Ok(p) => {
            p.open(&item.path);
            Some(Rc::new(p))
        }
        Err(e) => {
            crate::platform::log(&format!("video editor: {e}"));
            None
        }
    });
    let stop = player.clone();
    DisposableEffect(item.id, move || {
        let p = stop.clone();
        on_dispose(move || {
            if let Some(p) = &p {
                p.stop();
            }
        })
    });
    let close = on_close.clone();
    BackHandler(on_back = move || close());
    let state = player.as_ref().map(|p| p.state.get()).unwrap_or_default();
    let source_length = (if state.duration_ms > 0 { state.duration_ms } else { item.duration_ms as i64 }).max(1) as f32;
    let edits = remember_keyed(item.id, || mutable_state_of(None::<Edits>));
    // (made once the length is known)
    let known = state.duration_ms > 0 || item.duration_ms > 0;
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
    let kept = remember(|| mutable_state_of::<crate::ui::video_crop::Kept>((crate::ui::editor::crop::Ratio::Free, None)));
    // (the video edited's own size and turn, kept while another clip plays)
    let own = remember_keyed(item.id, || mutable_state_of(None::<((u32, u32), u32)>));
    let mine = state.path.as_deref() == Some(item.path.as_str()) && state.video_size.0 > 0;
    let (o, now) = (own.clone(), (state.video_size, state.rotation));
    SideEffect(move || {
        if mine && o.get() != Some(now) {
            o.set(Some(now));
        }
    });
    let (own_size, own_rotation) = own.get().unwrap_or(now);
    let shown = crate::ui::video_crop::shown_size(own_size, own_rotation, &edit);
    // (the text whose tools are open, in the text bar)
    let chosen_text = remember(|| mutable_state_of(None::<usize>));
    let saving = remember(|| mutable_state_of(Saving::No));
    let progress = remember(|| mutable_state_of(0.0f32));
    // the preview follows the edit: the part under the playhead, its speed and volume; past its end, the next
    let (p, e, ph, sc, cropping, ps) = (player.clone(), edit.clone(), playhead.clone(), scrubbing.clone(), bar.get() == Bar::Crop, paths.clone());
    let position = state.position_ms as f32;
    let paused = state.paused;
    SideEffect(move || {
        let Some(p) = &p else { return };
        if sc.get() {
            return;
        }
        let (i, source) = e.locate(ph.get());
        let seg = e.channels[0].segments[i];
        let (asked, playing) = p.opened();
        if asked.as_deref() != Some(ps[seg.clip].as_str()) {
            // (a part of another clip under the playhead: its file, from there)
            p.open_at(&ps[seg.clip], source as i64);
        } else if !playing || position < 0.0 {
            // (still opening: its position isn't the part's yet)
        } else if position >= seg.source_out - 30.0 {
            if i + 1 < e.channels[0].segments.len() {
                let next = e.channels[0].segments[i + 1];
                p.go_to(&ps[next.clip], next.source_in as i64);
                ph.set(e.starts()[i + 1]);
            } else if !paused {
                // the end: back to the start, paused
                p.toggle_pause();
                p.go_to(&ps[e.channels[0].segments[0].clip], e.channels[0].segments[0].source_in as i64);
                ph.set(0.0);
            }
        } else if position >= seg.source_in - 30.0 && !paused {
            ph.set(e.edit_time(i, position));
        }
        p.set_speed(seg.speed);
        p.set_volume(if e.channels[0].mute { 0.0 } else { (e.channels[0].level / 1.3).min(1.0) });
        p.set_rotation(e.look().quarter_turns * 90);
        // (the whole picture while the crop's frame is over it)
        p.set_crop(if cropping { None } else { e.source_crop(p.state.get().rotation as i32 / 90) });
    });
    // the look (the colour table) on the preview, as the edit's colours change
    let look_key = (edit.look().adjust, edit.look().filter, edit.look().filter_strength.to_bits());
    let (lp, le) = (player.clone(), edit.clone());
    LaunchedEffect(format!("{look_key:?}"), async move {
        let e = le.clone();
        let shader = with_context_background(Dispatchers::IO, move || async move { write_shader(&e) }).await;
        if let Some(p) = &lp {
            p.set_look(shader.as_deref());
        }
    });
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
        let (size, rotation) = (own_size, own_rotation);
        Rc::new(move || {
            let Some(h) = edits.get() else { return };
            let e = h.current().clone();
            let frame = crate::ui::video_crop::shown_size(size, rotation, &e);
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
    // another clip: picked from the library, added at the end
    let picking = remember(|| mutable_state_of(false));
    // the music: a sound file picked, copied into the cache (a path mpv and the exporter can read), then put in the edit
    let picked_music = remember(|| mutable_state_of(None::<String>));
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
                    if copied.is_some() {
                        pm.set(copied);
                    }
                });
            },
        ))
    };
    let pick_music: Rc<dyn Fn()> = Rc::new(move || music_picker.launch());
    let (pm2, em, cm) = (picked_music.clone(), edit.clone(), change.clone());
    LaunchedEffect(picked_music.get(), async move {
        if let Some(path) = pm2.get() {
            let mut n = em.clone();
            let volume = n.music().map_or(1.0, |m| m.volume);
            n.set_music(Some(sergi_edit::video::Music { path, volume }));
            pm2.set(None);
            cm(n);
        }
    });
    // the music's preview: a second mpv, sound only, following the playhead (looped) while the video plays
    let music_path = edit.music().map(|m| m.path.clone());
    let music_player: Option<Rc<Player>> = remember_keyed(music_path.clone(), || {
        let p = Player::new().ok()?;
        p.sound_only();
        p.pause();
        p.open(music_path.as_deref()?);
        Some(Rc::new(p))
    });
    let ending = music_player.clone();
    DisposableEffect(music_path.clone(), move || {
        let m = ending.clone();
        on_dispose(move || {
            if let Some(m) = &m {
                m.stop();
            }
        })
    });
    let (mp, mph, mvol) = (music_player.clone(), playhead.clone(), edit.music().map_or(0.0, |m| m.volume));
    let video_playing = player.is_some() && !state.paused && !scrubbing.get();
    let ms = music_player.as_ref().map(|m| m.state.get());
    SideEffect(move || {
        let (Some(m), Some(ms)) = (&mp, &ms) else { return };
        m.set_volume(mvol / 1.3);
        if !video_playing {
            if !ms.paused {
                m.pause();
            }
            return;
        }
        if ms.duration_ms <= 0 {
            return;
        }
        let want = mph.get() as i64 % ms.duration_ms;
        if ms.paused {
            m.seek_to(want);
            m.play();
        } else if (ms.position_ms - want).abs() > 400 {
            m.seek_to(want);
        }
    });
    let pick_clip: Rc<dyn Fn()> = {
        let p = picking.clone();
        Rc::new(move || p.set(true))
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
                    Box(
                        modifier = Modifier.fill_max_width().weight(1.0),
                        content_alignment = Alignment::Center,
                        content = move || {
                            let Some(p) = p.clone() else {
                                Text(string_resource_formatted(Res::string::video_error(), &[&"libmpv"]), color = Color::White);
                                return;
                            };
                            VideoSurface(p.clone(), Modifier.fill_max_size().padding_hv(24.dp(), 8.dp()));
                            if cropping_now {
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
                                    if let Some(p) = &p {
                                        p.toggle_pause();
                                    }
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
                    Timeline(edit.clone(), looked.get(), paths.clone(), playhead.clone(), scrubbing.clone(), selected.clone(), player.clone(), change.clone());
                    Tools(
                        edit.clone(),
                        bar.clone(),
                        selected.clone(),
                        playhead.clone(),
                        change.clone(),
                        kept.clone(),
                        shown,
                        chosen_text.clone(),
                        pick_clip.clone(),
                        pick_music.clone(),
                    );
                },
            );
            if picking.get() {
                let (p, e, c, s) = (picking.clone(), edit.clone(), change.clone(), selected.clone());
                let items = items.clone();
                crate::ui::glass::GlassSheet(
                    {
                        let p = p.clone();
                        Rc::new(move || p.set(false))
                    },
                    editor = true,
                    content = move || {
                        let (p, e, c, s) = (p.clone(), e.clone(), c.clone(), s.clone());
                        Box(
                            modifier = Modifier.fill_max_width().height(480.dp()),
                            content = {
                                let items = items.clone();
                                move || {
                                    let (p, e, c, s) = (p.clone(), e.clone(), c.clone(), s.clone());
                                    crate::ui::editor::layers::MediaGrid(
                                        items.clone(),
                                        MediaKind::Video,
                                        Rc::new(move |v: MediaItem| {
                                            let mut n = e.clone();
                                            let i = n.add_clip(v.path.clone(), v.duration_ms.max(1) as f32);
                                            s.set(Some(i));
                                            p.set(false);
                                            c(n);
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

/// The timeline: the parts' frames side by side, scrolling under the playhead in the middle; a tap selects a part
/// (yellow, with handles at its ends that trim it).
#[kompozable]
fn Timeline(
    edit: VideoEdit,
    frames: Vec<Vec<Option<PathBuf>>>,
    paths: Rc<Vec<String>>,
    playhead: MutableState<f32>,
    scrubbing: MutableState<bool>,
    selected: MutableState<Option<usize>>,
    player: Option<Rc<Player>>,
    change: Rc<dyn Fn(VideoEdit)>,
) {
    let density = LocalDensity.current();
    let px_per_ms = density.to_px(DP_PER_SECOND.dp()) / 1000.0;
    let handle_px = density.to_px(16.dp());
    let width = remember(|| mutable_state_of(1.0f32));
    let starts = edit.starts();
    let total = edit.length();
    // scrolling: the playhead moves, the preview shows its frame
    let scroll = {
        let (ph, sc, e, p, ps) = (playhead.clone(), scrubbing.clone(), edit.clone(), player.clone(), paths.clone());
        move |s: PointerInputScope| {
            let (ph1, sc1, sc2, sc3, e1, p1, p2, ps) = (ph.clone(), sc.clone(), sc.clone(), sc.clone(), e.clone(), p.clone(), p.clone(), ps.clone());
            async move {
                s.detect_horizontal_drag_gestures(move |_, dx: f32| {
                    let t = (ph1.get() - dx / px_per_ms).clamp(0.0, e1.length());
                    ph1.set(t);
                    if let Some(p) = &p1 {
                        let (i, source) = e1.locate(t);
                        p.go_to(&ps[e1.channels[0].segments[i].clip], source as i64);
                    }
                })
                .on_drag_start(move |_| {
                    sc1.set(true);
                    if let Some(p) = &p2
                        && !p.state.get().paused
                    {
                        p.toggle_pause();
                    }
                })
                .on_drag_end(move || sc2.set(false))
                .on_drag_cancel(move || sc3.set(false))
                .await
            }
        }
    };
    let w = width.clone();
    let offset = width.get() / 2.0 - playhead.get() * px_per_ms;
    Box(
        modifier = Modifier
            .fill_max_width()
            .height(84.dp())
            .clip_to_bounds()
            .on_size_changed(move |s: IntSize| w.set(s.width as f32))
            .pointer_input(("timeline", total.to_bits()), scroll),
        content = move || {
            // the parts, moved so the playhead is in the middle
            let (parts, frames, sel, e0) = (edit.channels[0].segments.clone(), frames.clone(), selected.clone(), edit.clone());
            Row(
                modifier = Modifier.align(Alignment::CenterStart).wrap_content_width(align = Alignment::Start, unbounded = true).graphics_layer(translation_x = offset),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    for (i, seg) in parts.iter().copied().enumerate() {
                        Part(i, seg, e0.clip_length(seg.clip), frames.get(seg.clip).cloned().unwrap_or_default(), sel.clone());
                    }
                },
            );
            // the selected part's trim handles, at its ends
            if let Some(i) = selected.get()
                && i < edit.channels[0].segments.len()
            {
                let seg = edit.channels[0].segments[i];
                let x0 = offset + starts[i] * px_per_ms;
                let x1 = x0 + seg.length() * px_per_ms;
                for (end, x) in [(false, x0 - handle_px), (true, x1)] {
                    let (e, c, p, ps) = (edit.clone(), change.clone(), player.clone(), paths.clone());
                    Box(
                        modifier = Modifier
                            .align(Alignment::CenterStart)
                            .graphics_layer(translation_x = x)
                            .width(16.dp())
                            .height(60.dp())
                            .clip(RoundedCornerShape(4.dp()))
                            .background(ACCENT)
                            .pointer_input(("handle", i, end, seg.source_in.to_bits(), seg.source_out.to_bits()), move |s: PointerInputScope| {
                                let (e, c, p, ps) = (e.clone(), c.clone(), p.clone(), ps.clone());
                                let moved = Rc::new(std::cell::RefCell::new(None::<VideoEdit>));
                                let (m1, m2) = (moved.clone(), moved.clone());
                                async move {
                                    s.detect_horizontal_drag_gestures(move |_, dx: f32| {
                                        let mut next = m1.borrow_mut().take().unwrap_or_else(|| e.clone());
                                        let s = next.channels[0].segments[i];
                                        let d = dx / px_per_ms * s.speed;
                                        if end {
                                            next.set_out(i, s.source_out + d)
                                        } else {
                                            next.set_in(i, s.source_in + d)
                                        }
                                        if let Some(p) = &p {
                                            let s = next.channels[0].segments[i];
                                            p.go_to(&ps[s.clip], if end { s.source_out } else { s.source_in } as i64);
                                        }
                                        *m1.borrow_mut() = Some(next);
                                    })
                                    .on_drag_end(move || {
                                        if let Some(n) = m2.borrow_mut().take() {
                                            c(n);
                                        }
                                    })
                                    .await
                                }
                            }),
                        content = || {},
                    );
                }
            }
            // the playhead
            Box(modifier = Modifier.align(Alignment::Center).width(2.dp()).fill_max_height().background(Color::White));
        },
    );
}

/// A part on the timeline: its frames; yellow when selected; its speed when not 1×.
#[kompozable]
fn Part(index: usize, seg: Segment, source_len: f32, frames: Vec<Option<PathBuf>>, selected: MutableState<Option<usize>>) {
    let on = selected.get() == Some(index);
    // (the timeline's scale exactly: the handles and the playhead are placed by the same reckoning)
    let width_dp = seg.length() / 1000.0 * DP_PER_SECOND;
    let tiles = ((width_dp / TILE_DP).ceil() as usize).max(1);
    let shape = RoundedCornerShape(6.dp());
    let mut m = Modifier.width(width_dp.dp()).height(60.dp()).padding_hv(1.dp(), 0.dp()).clip(shape.clone());
    if on {
        m = m.border(2.dp(), ACCENT, std::sync::Arc::new(shape.clone()));
    }
    let sel = selected.clone();
    Box(
        modifier = m.clickable(on_click = move || sel.set(if sel.get() == Some(index) { None } else { Some(index) })),
        content = move || {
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

/// The tool bar under the timeline: the main tools (editor, turn, sound); the editor's (back, split, speed, volume,
/// delete) acting on the selected part, else the one under the playhead.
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
    pick_clip: Rc<dyn Fn()>,
    pick_music: Rc<dyn Fn()>,
) {
    let target = selected.get().unwrap_or_else(|| edit.locate(playhead.get()).0).min(edit.channels[0].segments.len() - 1);
    let seg: Segment = edit.channels[0].segments[target];
    let mode = bar.get();
    Column(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()).padding_sides(top = 8.dp(), bottom = 12.dp()),
        content = move || {
            if mode == Bar::Speed {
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
                                    n.channels[0].segments[target].speed = sp;
                                    c(n);
                                }),
                                selected = seg.speed == sp,
                            );
                        });
                    }
                }));
            }
            if mode == Bar::Volume {
                let (e, c) = (edit.clone(), change.clone());
                // (the level is the channel's: every part's alike)
                let level = edit.channels[0].level;
                let live = remember_keyed(level.to_bits(), || mutable_state_of(level));
                let (l1, l2) = (live.clone(), live.clone());
                Text(format!("{} %", (live.get() * 100.0).round()), color = Color::White, modifier = Modifier.padding_hv(24.dp(), 0.dp()));
                ValueSlider(
                    live.get(),
                    on_value_change = move |v| l1.set(v),
                    value_range = 0.0..=2.0,
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        n.channels[0].level = (l2.get() * 20.0).round() / 20.0;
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
            if let (Bar::Music, Some(m)) = (mode, edit.music()) {
                let (e, c) = (edit.clone(), change.clone());
                let live = remember_keyed(m.volume.to_bits(), || mutable_state_of(m.volume));
                let (l1, l2) = (live.clone(), live.clone());
                let name = m.path.rsplit('/').next().unwrap_or("").to_string();
                Text(format!("{name}  {:.0} %", live.get() * 100.0), color = Color::White, max_lines = 1, modifier = Modifier.padding_hv(24.dp(), 0.dp()));
                ValueSlider(
                    live.get(),
                    on_value_change = move |v| l1.set(v),
                    on_value_change_finished = Some(Rc::new(move || {
                        let mut n = e.clone();
                        if let Some(m) = n.music() {
                            n.set_music(Some(sergi_edit::video::Music { volume: (l2.get() * 20.0).round() / 20.0, ..m }));
                        }
                        c(n);
                    })),
                    modifier = Modifier.padding_hv(24.dp(), 0.dp()),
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
                // the music: its volume is above
                if mode == Bar::Music {
                    let b0 = b.clone();
                    this.item(content = move || {
                        let b = b0.clone();
                        ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                    });
                    let pm = pick_music.clone();
                    this.item(content = move || {
                        let pm = pm.clone();
                        ToolTile(crate::ui::icons::LibraryMusic(), string_resource(Res::string::video_music_pick()), Color::White, Rc::new(move || pm()));
                    });
                    let (e0, c0) = (e.clone(), c.clone());
                    this.item(content = move || {
                        let (e, c) = (e0.clone(), c0.clone());
                        let has = e.music().is_some();
                        ToolTile(
                            crate::ui::icons::MusicOff(),
                            string_resource(Res::string::video_music_remove()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                n.set_music(None);
                                c(n);
                            }),
                            enabled = has,
                        );
                    });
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
                                n.set_look(|l| l.crop = None);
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
                    let (bm, em) = (b.clone(), e.clone());
                    this.item(content = move || {
                        let b = bm.clone();
                        ToolTile(
                            crate::ui::icons::MusicNote(),
                            string_resource(Res::string::video_music()),
                            Color::White,
                            Rc::new(move || b.set(Bar::Music)),
                            marked = em.music().is_some(),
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
                    let (e2, c2) = (e.clone(), c.clone());
                    this.item(content = move || {
                        let (e, c) = (e2.clone(), c2.clone());
                        let muted = e.channels[0].mute;
                        ToolTile(
                            if muted { crate::ui::icons::VolumeOff() } else { crate::ui::icons::VolumeUp() },
                            string_resource(if muted { Res::string::sound_off() } else { Res::string::sound_on() }),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                n.channels[0].mute = !n.channels[0].mute;
                                c(n);
                            }),
                            selected = muted,
                        );
                    });
                    return;
                }
                let b0 = b.clone();
                this.item(content = move || {
                    let b = b0.clone();
                    ToolTile(crate::ui::icons::ArrowBack(), string_resource(Res::string::back()), Color::White, Rc::new(move || b.set(Bar::Main)));
                });
                let (e1, c1, s1, ph1) = (e.clone(), c.clone(), s.clone(), ph.clone());
                this.item(content = move || {
                    let (e, c, s, ph) = (e1.clone(), c1.clone(), s1.clone(), ph1.clone());
                    ToolTile(
                        crate::ui::icons::ContentCut(),
                        string_resource(Res::string::video_split()),
                        Color::White,
                        Rc::new(move || {
                            let mut n = e.clone();
                            if let Some(i) = n.split_at(ph.get()) {
                                s.set(Some(i));
                                c(n);
                            }
                        }),
                    );
                });
                let pc = pick_clip.clone();
                this.item(content = move || {
                    let pc = pc.clone();
                    ToolTile(crate::ui::icons::VideoLibrary(), string_resource(Res::string::video_add_clip()), Color::White, Rc::new(move || pc()));
                });
                for (by, icon, label) in [
                    (-1isize, crate::ui::icons::ArrowLeft as fn() -> ImageVector, Res::string::video_earlier()),
                    (1, crate::ui::icons::ArrowRight, Res::string::video_later()),
                ] {
                    let (e, c, s) = (e.clone(), c.clone(), s.clone());
                    this.item(content = move || {
                        let (e, c, s) = (e.clone(), c.clone(), s.clone());
                        let j = target as isize + by;
                        let can = e.channels[0].segments.len() > 1 && j >= 0 && (j as usize) < e.channels[0].segments.len();
                        ToolTile(
                            icon(),
                            string_resource(label.clone()),
                            Color::White,
                            Rc::new(move || {
                                let mut n = e.clone();
                                if n.move_part(target, by) {
                                    s.set(Some(j as usize));
                                    c(n);
                                }
                            }),
                            enabled = can,
                        );
                    });
                }
                let b1 = b.clone();
                this.item(content = move || {
                    let b = b1.clone();
                    ToolTile(
                        crate::ui::icons::Speed(),
                        string_resource(Res::string::video_speed()),
                        Color::White,
                        Rc::new(move || b.set(if b.get() == Bar::Speed { Bar::Edit } else { Bar::Speed })),
                        selected = mode == Bar::Speed,
                    );
                });
                let b2 = b.clone();
                this.item(content = move || {
                    let b = b2.clone();
                    ToolTile(
                        crate::ui::icons::VolumeUp(),
                        string_resource(Res::string::video_volume()),
                        Color::White,
                        Rc::new(move || b.set(if b.get() == Bar::Volume { Bar::Edit } else { Bar::Volume })),
                        selected = mode == Bar::Volume,
                    );
                });
                let (e3, c3, s3) = (e.clone(), c.clone(), s.clone());
                this.item(content = move || {
                    let (e, c, s) = (e3.clone(), c3.clone(), s3.clone());
                    let can = e.channels[0].segments.len() > 1;
                    ToolTile(
                        crate::ui::icons::Delete(),
                        string_resource(Res::string::delete()),
                        Color::White,
                        Rc::new(move || {
                            let mut n = e.clone();
                            if n.delete(target) {
                                s.set(None);
                                c(n);
                            }
                        }),
                        enabled = can,
                    );
                });
            }));
        },
    );
}

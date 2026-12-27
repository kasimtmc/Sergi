//! The video player's screen: the picture, the controls over it, the gestures. The picture is KompozR's own player
//! (the phone's decoders, drawn by KompozR); what it can't open, or whose sound it can't decode, plays on mpv (its
//! own surface, under the UI) from where it was.
//! A tap shows or hides the controls (they hide after 3 s of playing; on a desktop the mouse moving over it brings them back and keeps them up); double tap on the left or right seeks
//! (10 s, or as the settings say); two fingers zoom the picture (1× to 4×) where they are and move it; a horizontal drag seeks; a vertical drag on the left changes the brightness, on the right the volume.
//! Turned as the phone is held (its sensor, whatever the app's lock); full screen by its button (the system bars
//! hidden); picture-in-picture
//! by its button or by itself when the user leaves while it plays, with a play/pause action and no controls there.

use crate::Res;
use crate::player::Player;
use crate::player::engine::{Engine, Play, Zoom, choose, counts_hidden_sound};
use crate::player::own::{Kompoz, copy, descriptor, hides_sound, rewind, sound_for_mpv, uri_of, use_own_engine};
use crate::ui::labels::duration_text;
use crate::ui::track_sheet::TrackSheet;
use kompoz::prelude::*;
use kompoz::ui::platform::PointerIcon;
use kompoz::ui::input::{AwaitPointerEventScope, PointerEvent, PointerEventPass, PointerEventType, PointerInputChange, PointerInputScope, PointerType};
use plyg_mpv::player::{SPEEDS, level_from_drag, seek_from_drag};
use std::os::fd::AsRawFd;
use std::rc::Rc;

/// How far a double tap and the buttons jump.
fn seek_ms() -> i64 {
    crate::settings::get().seek_step as i64 * 1000
}

/// What a drag on the picture does, decided by its first move.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    None,
    Seek { from_ms: i64, dx: f32 },
    Volume { from: f32, dy: f32 },
    Brightness { from: f32, dy: f32 },
    /// A vertical drag while the settings have them off.
    Ignored,
}

/// The brightness a first drag starts from while the system's is in use (the app can't read that one).
const BRIGHTNESS_START: f32 = 0.5;

#[kompozable]
pub fn PlayerScreen(source: String, title: String, on_close: Rc<dyn Fn()>) {
    // mpv from the start for containers KompozR's engine doesn't read, or when the settings say so; else KompozR's, mpv if it can't (from where it
    // was: the position)
    let mpv_picture = crate::platform::bridge().has(crate::platform::Feature::MpvPicture);
    let first = choose(&source, crate::settings::get().always_mpv, false, false, mpv_picture);
    let on_mpv = remember_keyed(source.clone(), || mutable_state_of((first == Play::Mpv).then_some(0i64)));
    // (only mpv could play it, and its picture can't be shown here)
    let not_here = remember_keyed(source.clone(), || mutable_state_of(first == Play::NotHere));
    let close = on_close.clone();
    BackHandler(on_back = move || close());
    if not_here.get() {
        NotHereScreen(source.clone(), title.clone(), on_close.clone());
        return;
    }
    // Konrul's fling sends the video (a file; one another app gave as a descriptor can't be passed on).
    let shown_source = source.clone();
    DisposableEffect(source.clone(), || {
        // (what the screen under it showed, put back as it closes)
        let before = crate::platform::shown_now();
        let shown = if shown_source.starts_with("fd") {
            Vec::new()
        } else {
            vec![crate::platform::Shown::File { path: shown_source.clone().into(), mime: "video/*".into() }]
        };
        crate::platform::set_shown(&shown);
        on_dispose(move || crate::platform::set_shown(&before))
    });
    // KompozR's engine reads the same open file as mpv will: mpv waits until it is closed
    let shared = remember_keyed(source.clone(), || mutable_state_of(false));
    let (both, taken, again) = (shared.clone(), on_mpv.get().is_some(), source.clone());
    LaunchedEffect((source.clone(), taken), async move {
        if taken && both.get() {
            delay(400).await;
            rewind(&again);
            both.set(false);
        }
    });
    match on_mpv.get() {
        Some(_) if shared.get() => Box(modifier = Modifier.fill_max_size().background(Color::Black)),
        Some(at) => key(&format!("mpv:{source}"), || MpvScreen(source.clone(), title.clone(), on_close.clone(), at)),
        None => key(&format!("kompoz:{source}"), || {
            KompozScreen(source.clone(), title.clone(), on_close.clone(), on_mpv.clone(), shared.clone(), not_here.clone(), mpv_picture)
        }),
    }
}

/// The player on KompozR's own engine; a failure (it can't open the media, or plays it without its sound) moves it to
/// mpv at the position it had.
#[kompozable]
fn KompozScreen(
    source: String,
    title: String,
    on_close: Rc<dyn Fn()>,
    on_mpv: MutableState<Option<i64>>,
    shared: MutableState<bool>,
    not_here: MutableState<bool>,
    mpv_picture: bool,
) {
    // (playing without the sound KompozR's engine can't decode, where mpv can't take it)
    let muted = remember_keyed(source.clone(), || mutable_state_of(false));
    use_own_engine();
    let state = kompoz::media_player::remember_video_player_state();
    let engine: Rc<Kompoz> = remember_keyed(source.clone(), || {
        let style = state.subtitle_text_style();
        let size = style.font_size * (crate::settings::get().subtitle_size as f32 / 100.0);
        state.set_subtitle_text_style(TextStyle { font_size: size, ..style });
        Rc::new(Kompoz::new(state.clone()))
    });
    // (another app's file, opened again or its descriptor copied: kept while KompozR's engine plays it)
    let lent = remember_keyed(source.clone(), || Rc::new(std::cell::RefCell::new(None::<std::fs::File>)));
    let (opening, opened, mpv, quiet_note) = (state.clone(), source.clone(), on_mpv.clone(), muted.clone());
    LaunchedEffect(source.clone(), async move {
        let source = opened;
        // (another device's lighter copy is H.264 and AAC, and each reading of it costs that computer a conversion:
        // not probed)
        if crate::remote::live(&source).is_none() && sound_for_mpv(&source).await {
            if choose(&source, false, false, true, mpv_picture) == Play::Mpv {
                rewind(&source);
                mpv.set(Some(0));
                return;
            }
            quiet_note.set(true);
        }
        rewind(&source);
        // (the descriptor stays mpv's, should it take over: the file is opened again, or where that isn't allowed the
        // descriptor copied, which shares its reading position)
        let uri = match descriptor(&source) {
            Some(fd) => {
                let again = std::fs::File::open(format!("/proc/self/fd/{fd}")).ok();
                shared.set(again.is_none());
                *lent.borrow_mut() = again.or_else(|| copy(&source));
                lent.borrow().as_ref().map_or_else(|| uri_of(&source), |f| format!("fd:{}", f.as_raw_fd()))
            }
            None => uri_of(&source),
        };
        opening.open_uri(uri);
    });
    let now = engine.state();
    let failed = now.error.is_some();
    let hides = remember_keyed(source.clone(), || mutable_state_of(false));
    let (looked, found) = (source.clone(), hides.clone());
    LaunchedEffect(source.clone(), async move {
        found.set(with_context_background(Dispatchers::IO, move || async move { hides_sound(&looked) }).await);
    });
    let silent = engine.sound_missing(counts_hidden_sound(hides.get(), cfg!(target_os = "android")));
    // the media's own subtitles off as it opens, when the settings say so (once its tracks are known)
    let has_subtitles = now.tracks.subtitles.iter().any(|t| !t.external);
    let quiet = engine.clone();
    LaunchedEffect(has_subtitles, async move {
        if has_subtitles && !crate::settings::get().subtitles {
            quiet.set_subtitle(None);
        }
    });
    let (watch, to_mpv, nowhere, quiet_note, failed_source) = (engine.clone(), on_mpv.clone(), not_here.clone(), muted.clone(), source.clone());
    LaunchedEffect((failed, silent), async move {
        if !failed && !silent {
            return;
        }
        // (a moment for the sound's track to start before calling it missing)
        if silent {
            delay(600).await;
            if !watch.sound_missing(counts_hidden_sound(hides.get(), cfg!(target_os = "android"))) {
                return;
            }
        }
        match choose(&failed_source, false, failed, silent, mpv_picture) {
            Play::Mpv => {}
            Play::Own => {
                quiet_note.set(true);
                return;
            }
            Play::NotHere => {
                crate::platform::log(&format!("video: KompozR's engine can't play it ({:?}), and mpv can't show it here", watch.state().error));
                watch.stop();
                nowhere.set(true);
                return;
            }
        }
        let at = watch.state().position_ms.max(0);
        // (from its start if it only just began: the first words weren't heard)
        let at = if silent && at < 2000 { 0 } else { at };
        crate::platform::log(&format!("video: KompozR's engine can't play it ({:?}), on mpv from {at} ms", watch.state().error));
        watch.stop();
        to_mpv.set(Some(at));
    });
    let (picture, zoom) = (state.clone(), engine.zoom.clone());
    let surface: Rc<dyn Fn(Modifier)> = Rc::new(move |m: Modifier| {
        let z = zoom.get();
        let m = m.graphics_layer(scale_x = z.factor, scale_y = z.factor, translation_x = z.x, translation_y = z.y);
        kompoz::media_player::VideoPlayerSurface(picture.clone(), modifier = m);
    });
    Box(
        modifier = Modifier.fill_max_size(),
        content = move || {
            PlayerView(source.clone(), title.clone(), on_close.clone(), engine.clone() as Rc<dyn Engine>, surface.clone());
            if muted.get() {
                Text(
                    string_resource(Res::string::player_no_sound()),
                    color = Color::White,
                    style = MaterialTheme::typography().body_small,
                    modifier = Modifier
                        .align(Alignment::TopCenter)
                        .padding_sides(top = 72.dp())
                        .background(Color::Black.copy(alpha = 0.6), std::sync::Arc::new(RoundedCornerShape(12.dp())))
                        .padding_hv(12.dp(), 6.dp()),
                );
            }
        },
    );
}

/// A video only mpv could play, where its picture can't be shown: said plainly, and offered to the desktop's player.
#[kompozable]
fn NotHereScreen(source: String, title: String, on_close: Rc<dyn Fn()>) {
    let uris = LocalUriHandler.current();
    Box(
        modifier = Modifier.fill_max_size().background(Color::Black).window_insets_padding(WindowInsets::safe_drawing()),
        content = move || {
            let close = on_close.clone();
            IconButton(
                on_click = move || close(),
                modifier = Modifier.align(Alignment::TopStart).padding(4.dp()),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
            );
            let (uris, source, title) = (uris.clone(), source.clone(), title.clone());
            Column(
                modifier = Modifier.align(Alignment::Center).padding(32.dp()),
                horizontal_alignment = Alignment::CenterHorizontally,
                vertical_arrangement = Arrangement::spaced_by(12.dp()),
                content = move || {
                    Text(title.clone(), color = Color::White, style = MaterialTheme::typography().title_medium, text_align = TextAlign::Center);
                    Text(
                        string_resource(Res::string::player_not_here()),
                        color = Color::White.copy(alpha = 0.8),
                        text_align = TextAlign::Center,
                    );
                    let (uris, uri) = (uris.clone(), file_uri(&source));
                    Button(on_click = move || uris.open_uri(&uri), content = || Text(string_resource(Res::string::open_with_other())));
                },
            );
        },
    );
}

/// A path as a `file://` URI (its bytes outside a URI's plain ones written as %XX).
fn file_uri(path: &str) -> String {
    // (a path given on the command line may be relative: to where Sergi was started)
    let path = std::path::absolute(path).map_or_else(|_| path.to_string(), |p| p.to_string_lossy().into_owned());
    let mut uri = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// The player on mpv, from `at` ms.
#[kompozable]
fn MpvScreen(source: String, title: String, on_close: Rc<dyn Fn()>, at: i64) {
    let player: Option<Rc<Player>> = remember_keyed(source.clone(), || match Player::new() {
        Ok(p) => {
            let s = crate::settings::get();
            p.set_subtitle_scale(s.subtitle_size as f32 / 100.0);
            if !s.subtitles {
                p.set_subtitle(None);
            }
            p.open_at(&source, at);
            Some(Rc::new(p))
        }
        Err(e) => {
            crate::platform::log(&format!("video player: {e}"));
            None
        }
    });
    let Some(player) = player else {
        Box(
            modifier = Modifier.fill_max_size().background(Color::Black),
            content_alignment = Alignment::Center,
            content = || Text(string_resource_formatted(Res::string::video_error(), &[&"libmpv"]), color = Color::White),
        );
        return;
    };
    let p = player.clone();
    let surface: Rc<dyn Fn(Modifier)> = Rc::new(move |m: Modifier| VideoSurface(p.clone(), m));
    PlayerView(source, title, on_close, player as Rc<dyn Engine>, surface);
}

/// The screen over an engine: `surface` draws the picture (filling what it is given).
#[kompozable]
fn PlayerView(source: String, title: String, on_close: Rc<dyn Fn()>, player: Rc<dyn Engine>, surface: Rc<dyn Fn(Modifier)>) {
    // (another device's video as its lighter copy: shown whole, seeking opens it again from there)
    let paused_at = remember_keyed(source.clone(), || Rc::new(std::cell::Cell::new(None::<std::time::Instant>)));
    let player: Rc<dyn Engine> = match crate::remote::live(&source) {
        Some(live) => {
            let again = source.clone();
            let reopen: Rc<dyn Fn(i64)> = Rc::new(move |at| crate::ui::remote::reopen_live(&again, at));
            Rc::new(crate::player::engine::LiveEngine { inner: player, live, reopen, paused_at })
        }
        None => player,
    };
    // Leaving the screen stops it (Android keeps picture-in-picture's parameters: they are cleared too).
    let (stopping, leaving_activity) = (player.clone(), LocalActivity.current());
    DisposableEffect(source.clone(), move || {
        let (p, a) = (stopping.clone(), leaving_activity.clone());
        on_dispose(move || {
            p.stop();
            if let Some(activity) = &a {
                activity.set_picture_in_picture_params(
                    &PictureInPictureParamsBuilder().set_auto_enter_enabled(false).set_actions(Vec::new()).build(),
                );
            }
        })
    });
    // The app stopped (picture-in-picture's window swept away, the app left while paused, the screen off): it pauses
    // (entering picture-in-picture only pauses the activity: it plays on there).
    let stopped = player.clone();
    LifecycleEventEffect(LifecycleEvent::OnStop, on_event = move || stopped.pause());
    let state = player.state();
    // (another device's video opened again in the other quality: from where it was, once its length is known)
    let (known, starting, start_source) = (state.duration_ms > 0, player.clone(), source.clone());
    LaunchedEffect((source.clone(), known), async move {
        if known {
            if let Some(at) = crate::remote::take_start(&start_source) {
                starting.seek_to(at);
            }
        }
    });
    let controls = remember(|| mutable_state_of(true));
    // (the desktop's mouse moving over the player: how many times, so that each move starts the 3 s again)
    let moved = remember(|| mutable_state_of(0u32));
    let tracks_open = remember(|| mutable_state_of(false));
    let looping = remember(|| mutable_state_of(false));
    // full screen: the window's own (the desktop's full screen, the phone's system bars hidden), left as the player
    // closes
    let full = LocalWindowFullscreen.current();
    let leaving = full.clone();
    DisposableEffect((), move || {
        let f = leaving.clone();
        on_dispose(move || {
            if f.is_fullscreen() {
                f.set_fullscreen(false);
            }
        })
    });
    let volume = remember(|| mutable_state_of(1.0f32));
    let drag = remember(|| mutable_state_of(Drag::None));
    // The window's brightness while the player is shown (none: the system's).
    let brightness = remember(|| mutable_state_of(None::<f32>));
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    let in_pip = remember_is_in_pip_mode();
    let activity = LocalActivity.current();
    // Picture-in-picture's parameters: the video's shape, entered by itself as the user leaves while it plays, a
    // play/pause action.
    let (pip_player, pip_activity) = (player.clone(), activity.clone());
    let pip_title = string_resource(Res::string::play_pause());
    LaunchedEffect((state.paused, state.video_size, state.rotation), async move {
        let Some(activity) = pip_activity else { return };
        // (a weak reference: the activity keeps its actions after the player is gone)
        let p = Rc::downgrade(&pip_player);
        let icon = if state.paused { "ic_media_play" } else { "ic_media_pause" };
        let toggle = RemoteAction(RemoteActionIcon::create_with_resource("android", icon), pip_title.clone(), pip_title.clone(), move || {
            if let Some(p) = p.upgrade() {
                p.toggle_pause();
            }
        });
        let (w, h) = state.video_size;
        let (w, h) = if state.rotation % 180 == 90 { (h, w) } else { (w, h) };
        let ratio = (w > 0 && h > 0).then(|| Rational(w as i32, h as i32));
        let params = PictureInPictureParamsBuilder()
            .set_aspect_ratio(ratio)
            .set_auto_enter_enabled(!state.paused)
            .set_seamless_resize_enabled(false)
            .set_actions(vec![toggle])
            .build();
        activity.set_picture_in_picture_params(&params);
    });
    // Hidden after 3 s while playing (since the mouse last moved over it, on a desktop).
    LaunchedEffect((controls.get(), state.paused, moved.get()), async {
        if controls.get() && !state.paused {
            delay(3000).await;
            controls.set(false);
        }
    });
    // Taps and drags, each its own pointer input (as Compose does two detectors).
    let taps = {
        let (player, controls, size) = (player.clone(), controls.clone(), size.clone());
        move |s: PointerInputScope| {
            let (p, c, w) = (player.clone(), controls.clone(), size.clone());
            async move {
                s.detect_tap_gestures()
                    .on_tap(move |_| c.set(!c.get()))
                    .on_double_tap(move |at| p.seek_by(if at.x < w.get().0 / 2.0 { -seek_ms() } else { seek_ms() }))
                    .await
            }
        }
    };
    let drags = {
        let (player, drag, volume, size, brightness) = (player.clone(), drag.clone(), volume.clone(), size.clone(), brightness.clone());
        move |s: PointerInputScope| {
            let (p2, p3, d1, d2, d3, v1, w2, w3, b1) = (
                player.clone(), player.clone(), drag.clone(), drag.clone(), drag.clone(), volume.clone(), size.clone(), size.clone(), brightness.clone(),
            );
            async move {
                s.detect_drag_gestures(move |change: &PointerInputChange, delta: Offset| {
                    let d = match d1.get() {
                        Drag::None if delta.x.abs() > delta.y.abs() => Drag::Seek { from_ms: p2.state().position_ms, dx: delta.x },
                        Drag::None if !crate::settings::get().swipes => Drag::Ignored,
                        Drag::None if change.position.x < w2.get().0 / 2.0 => {
                            Drag::Brightness { from: b1.get().unwrap_or(BRIGHTNESS_START), dy: delta.y }
                        }
                        Drag::None => Drag::Volume { from: v1.get(), dy: delta.y },
                        Drag::Seek { from_ms, dx } => Drag::Seek { from_ms, dx: dx + delta.x },
                        Drag::Volume { from, dy } => Drag::Volume { from, dy: dy + delta.y },
                        Drag::Brightness { from, dy } => Drag::Brightness { from, dy: dy + delta.y },
                        Drag::Ignored => Drag::Ignored,
                    };
                    match d {
                        Drag::Volume { from, dy } => {
                            let level = level_from_drag(from, dy, w2.get().1);
                            v1.set(level);
                            p2.set_volume(level);
                        }
                        // (never quite 0: the screen would go black)
                        Drag::Brightness { from, dy } => b1.set(Some(level_from_drag(from, dy, w2.get().1).max(0.01))),
                        _ => {}
                    }
                    d1.set(d);
                })
                .on_drag_end(move || {
                    if let Drag::Seek { from_ms, dx } = d2.get() {
                        let st = p3.state();
                        p3.seek_to(from_ms + seek_from_drag(dx, w3.get().0, st.duration_ms));
                    }
                    d2.set(Drag::None);
                })
                .on_drag_cancel(move || d3.set(Drag::None))
                .await
            }
        }
    };
    // Two fingers zoom and move the picture (one finger is left to the drags). Seen before the drags and the controls:
    // what two fingers do is nobody else's.
    let zoom = remember(|| mutable_state_of(Zoom::FITTED));
    let (vw, vh) = if state.rotation % 180 == 90 { (state.video_size.1, state.video_size.0) } else { state.video_size };
    let shape = if vw > 0 && vh > 0 { vw as f32 / vh as f32 } else { 16.0 / 9.0 };
    // the picture as it is fitted in the window
    let fitted = move |(w, h): (f32, f32)| (w.min(h * shape), h.min(w / shape));
    let pinch = {
        let (zoom, player, size) = (zoom.clone(), player.clone(), size.clone());
        move |s: PointerInputScope| {
            let (zoom, player, size) = (zoom.clone(), player.clone(), size.clone());
            async move {
                s.await_pointer_event_scope(move |s| async move {
                    loop {
                        let e = s.await_pointer_event_with(PointerEventPass::Initial).await;
                        if e.changes.iter().filter(|c| c.pressed && c.previous_pressed).count() < 2 {
                            continue;
                        }
                        let (from, pan, window) = (e.calculate_centroid(false), e.calculate_pan(), size.get());
                        let from = (from.x - window.0 / 2.0, from.y - window.1 / 2.0);
                        let to = zoom.get().pinched(from, (pan.x, pan.y), e.calculate_zoom(), fitted(window), window);
                        if to != zoom.get() {
                            zoom.set(to);
                            player.set_zoom(to, fitted(window));
                        }
                        e.changes.iter().for_each(|c| c.consume());
                    }
                })
                .await
            }
        }
    };
    // (the phone turned, picture-in-picture: its edges are elsewhere)
    let (z, zp, window_size) = (zoom.clone(), player.clone(), size.get());
    LaunchedEffect((window_size.0 as i32, window_size.1 as i32, vw, vh), async move {
        if z.get() != Zoom::FITTED {
            let to = z.get().kept(fitted(window_size), window_size);
            z.set(to);
            zp.set_zoom(to, fitted(window_size));
        }
    });
    let resized = size.clone();
    let window = Modifier
        .fill_max_size()
        .background(Color::Black)
        .keep_screen_on()
        .screen_orientation(ActivityInfo::SCREEN_ORIENTATION_SENSOR)
        .screen_brightness(brightness.get().unwrap_or(WindowManagerLayoutParams::BRIGHTNESS_OVERRIDE_NONE));
    // the system bars hidden in full screen, and whenever the phone is held sideways
    let (w, h) = size.get();
    let hide_bars = full.is_fullscreen() || w > h;
    let window = if hide_bars { window.hide_system_bars() } else { window };
    let mouse_moved = {
        let (controls, moved) = (controls.clone(), moved.clone());
        move |_: &AwaitPointerEventScope, e: &PointerEvent| {
            if e.changes.iter().any(|c| c.r#type == PointerType::Mouse) {
                controls.set(true);
                moved.set(moved.get().wrapping_add(1));
            }
        }
    };
    Box(
        modifier = window
            .on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32)))
            .pointer_input((source.clone(), 2, shape.to_bits()), pinch)
            .pointer_input((source.clone(), 0), taps)
            // a desktop's mouse coming over it or moving brings the controls back (and keeps them while it moves)
            .on_pointer_event(PointerEventType::Enter, pass = PointerEventPass::Initial, on_event = mouse_moved.clone())
            .on_pointer_event(PointerEventType::Move, pass = PointerEventPass::Initial, on_event = mouse_moved.clone())
            .pointer_hover_icon(cursor_over_video(full.is_fullscreen(), controls.get()))
            .pointer_input((source.clone(), 1), drags),
        content = move || {
            // The picture (mpv's: a surface of its own under the controls, which show through its hole)
            surface(Modifier.fill_max_size().picture_in_picture_source_rect_hint());
            if in_pip {
                return;
            }
            match drag.get() {
                Drag::Seek { from_ms, dx } => {
                    let to = (from_ms + seek_from_drag(dx, size.get().0, state.duration_ms)).clamp(0, state.duration_ms.max(0));
                    CenterLabel(format!("{} / {}", duration_text(to as u64), duration_text(state.duration_ms as u64)));
                }
                Drag::Volume { .. } => {
                    let v = (volume.get() * 100.0).round() as i32;
                    CenterLabel(string_resource_formatted(Res::string::volume(), &[&v]));
                }
                Drag::Brightness { .. } => {
                    let v = (brightness.get().unwrap_or(BRIGHTNESS_START) * 100.0).round() as i32;
                    CenterLabel(string_resource_formatted(Res::string::brightness(), &[&v]));
                }
                Drag::None | Drag::Ignored => {}
            }
            if let Some(e) = state.error.clone() {
                CenterLabel(string_resource_formatted(Res::string::video_error(), &[&e]));
            }
            if controls.get() {
                Controls(player.clone(), state.clone(), source.clone(), title.clone(), on_close.clone(), looping.clone(), tracks_open.clone(), full.clone());
            }
            if tracks_open.get() {
                let t = tracks_open.clone();
                TrackSheet(player.clone(), state.tracks.clone(), Rc::new(move || t.set(false)));
            }
        },
    );
}

#[kompozable]
fn CenterLabel(text: String) {
    Box(
        modifier = Modifier.fill_max_size(),
        content_alignment = Alignment::Center,
        content = move || {
            Text(
                text.clone(),
                color = Color::White,
                style = MaterialTheme::typography().title_medium,
                modifier = Modifier.background(Color::Black.copy(alpha = 0.5)).padding_hv(16.dp(), 8.dp()),
            )
        },
    );
}

#[kompozable]
fn Controls(
    player: Rc<dyn Engine>,
    state: plyg_mpv::player::PlayerState,
    source: String,
    title: String,
    on_close: Rc<dyn Fn()>,
    looping: MutableState<bool>,
    tracks_open: MutableState<bool>,
    full: WindowFullscreen,
) {
    // The slider's position while the finger is on it (seeks when let go).
    let scrub = remember(|| mutable_state_of(None::<f32>));
    let duration = state.duration_ms.max(1) as f32;
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black.copy(alpha = 0.35)),
        content = move || {
            // top: back, title
            Row(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding(4.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = || {
                    let close = on_close.clone();
                    IconButton(
                        on_click = move || close(),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
                    );
                    Text(title.clone(), color = Color::White, max_lines = 1, modifier = Modifier.weight(1.0));
                    // (another device's video: SD or HD)
                    let p = player.clone();
                    crate::ui::remote::PlayerQuality(source.clone(), Rc::new(move || p.state().position_ms.max(0)));
                },
            );
            // middle: back, play/pause, forward
            let step = crate::settings::get().seek_step as i32;
            let (back_icon, forward_icon) = (crate::ui::icons::Replay(), crate::ui::icons::Forward());
            Row(
                modifier = Modifier.fill_max_width().weight(1.0),
                horizontal_arrangement = Arrangement::spaced_by_aligned(32.dp(), Alignment::CenterHorizontally),
                vertical_alignment = Alignment::CenterVertically,
                content = || {
                    let (a, b, c) = (player.clone(), player.clone(), player.clone());
                    IconButton(
                        on_click = move || a.seek_by(-seek_ms()),
                        modifier = Modifier.size(56.dp()),
                        content = || crate::ui::tip::TipIcon(back_icon.clone(), Some(string_resource_formatted(Res::string::seek_back(), &[&step])), tint = Color::White, modifier = Modifier.size(36.dp())),
                    );
                    let paused = state.paused || state.ended;
                    FilledIconButton(
                        on_click = move || b.toggle_pause(),
                        modifier = Modifier.size(72.dp()),
                        content = move || {
                            crate::ui::tip::TipIcon(
                                if paused { crate::ui::icons::PlayArrow() } else { crate::ui::icons::Pause() },
                                Some(string_resource(if paused { Res::string::play() } else { Res::string::pause() })),
                                modifier = Modifier.size(40.dp()),
                            )
                        },
                    );
                    IconButton(
                        on_click = move || c.seek_by(seek_ms()),
                        modifier = Modifier.size(56.dp()),
                        content = || crate::ui::tip::TipIcon(forward_icon.clone(), Some(string_resource_formatted(Res::string::seek_forward(), &[&step])), tint = Color::White, modifier = Modifier.size(36.dp())),
                    );
                },
            );
            // bottom: the time line, then speed, loop, tracks
            let position = scrub.get().unwrap_or(state.position_ms as f32).min(duration);
            Column(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()).padding_hv(16.dp(), 8.dp()),
                content = || {
                    let (s1, s2, p) = (scrub.clone(), scrub.clone(), player.clone());
                    crate::ui::slider::ValueSlider(
                        position,
                        on_value_change = move |v: f32| s1.set(Some(v)),
                        value_range = 0.0..=duration,
                        on_value_change_finished = Some(Rc::new(move || {
                            if let Some(v) = s2.get() {
                                p.seek_to(v as i64);
                            }
                            s2.set(None);
                        })),
                        color = MaterialTheme::color_scheme().primary,
                        thumb = 16.dp(),
                    );
                    Row(
                        modifier = Modifier.fill_max_width(),
                        vertical_alignment = Alignment::CenterVertically,
                        content = || {
                            Text(
                                format!("{} / {}", duration_text(position as u64), duration_text(state.duration_ms.max(0) as u64)),
                                color = Color::White,
                                style = MaterialTheme::typography().label_medium,
                                modifier = Modifier.weight(1.0),
                            );
                            let (a, b) = (player.clone(), player.clone());
                            let speed = state.speed as f32;
                            // the speeds in a menu (up and down)
                            let menu = remember(|| mutable_state_of(false));
                            let m = menu.clone();
                            Box(content = move || {
                                let (open, close) = (m.clone(), m.clone());
                                TextButton(
                                    on_click = move || open.set(true),
                                    content = move || Text(format!("{speed}×"), color = Color::White),
                                );
                                let (dismiss, a) = (m.clone(), a.clone());
                                DropdownMenu(
                                    expanded = m.get(),
                                    on_dismiss_request = move || dismiss.set(false),
                                    modifier = crate::ui::glass::menu(),
                                    container_color = Color::Transparent,
                                    shadow_elevation = 0.dp(),
                                    tonal_elevation = 0.dp(),
                                    content = move || {
                                        for s in SPEEDS {
                                            let (a, close) = (a.clone(), close.clone());
                                            let on = (s - speed).abs() < 1e-3;
                                            DropdownMenuItem(
                                                text = move || Text(format!("{s}×"), font_weight = if on { Some(FontWeight::Bold) } else { None }),
                                                on_click = move || {
                                                    a.set_speed(s);
                                                    close.set(false);
                                                },
                                            );
                                        }
                                    },
                                );
                            });
                            let l = looping.clone();
                            IconButton(
                                on_click = move || {
                                    l.set(!l.get());
                                    b.set_looping(l.get());
                                },
                                content = || {
                                    crate::ui::tip::TipIcon(
                                        if looping.get() { crate::ui::icons::RepeatOne() } else { crate::ui::icons::Repeat() },
                                        Some(string_resource(Res::string::loop_())),
                                        tint = if looping.get() { MaterialTheme::color_scheme().primary } else { Color::White },
                                    )
                                },
                            );
                            let t = tracks_open.clone();
                            IconButton(
                                on_click = move || t.set(true),
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Subtitles(), Some(string_resource(Res::string::tracks())), tint = Color::White),
                            );
                            let f = full.clone();
                            IconButton(
                                on_click = move || f.set_fullscreen(!f.is_fullscreen()),
                                content = || {
                                    crate::ui::tip::TipIcon(
                                        if full.is_fullscreen() { crate::ui::icons::FullscreenExit() } else { crate::ui::icons::Fullscreen() },
                                        Some(string_resource(if full.is_fullscreen() { Res::string::exit_full_screen() } else { Res::string::full_screen() })),
                                        tint = Color::White,
                                    )
                                },
                            );
                            if let Some(activity) = LocalActivity.current() {
                                IconButton(
                                    on_click = move || {
                                        activity.enter_picture_in_picture_mode(&PictureInPictureParamsBuilder().build());
                                    },
                                    content = || {
                                        crate::ui::tip::TipIcon(
                                            crate::ui::icons::PictureInPicture(),
                                            Some(string_resource(Res::string::picture_in_picture())),
                                            tint = Color::White,
                                        )
                                    },
                                );
                            }
                        },
                    );
                },
            );
        },
    );
}

/// Where a player's mpv draws: a surface of its own under the composable (what is over it shows through its hole).
#[kompozable]
pub fn VideoSurface(player: Rc<Player>, modifier: Modifier) {
    DisposableEffect((), || {
        super::privacy::surfaces(1);
        on_dispose(|| super::privacy::surfaces(-1))
    });
    // The desktop: KompozR's mpv draws its frames inside the window.
    #[cfg(not(target_os = "android"))]
    if let Some(window) = player.window() {
        kompoz::mpv::MpvPlayer(window, modifier = modifier);
        return;
    }
    AndroidExternalSurface(
        modifier = modifier,
        on_init = move |scope| {
            let sp = player.clone();
            scope.on_surface(move |_, surface, width, height| {
                let sp = sp.clone();
                async move {
                    sp.attach_surface(Some(surface.java_surface() as i64), (width, height));
                    let (a, b) = (sp.clone(), sp.clone());
                    surface.on_changed(move |_, w, h| a.surface_resized((w, h)));
                    // (mpv stops drawing into it before this returns: setting vo waits for it)
                    surface.on_destroyed(move |_| b.attach_surface(None, (0, 0)));
                }
            });
        },
    );
}

/// The mouse's cursor over the video: hidden in full screen while the controls are (moving the mouse brings both
/// back), else the usual one.
pub(crate) fn cursor_over_video(full_screen: bool, controls_shown: bool) -> PointerIcon {
    if full_screen && !controls_shown { PointerIcon::Hidden } else { PointerIcon::Default }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_hides_only_in_full_screen_with_the_controls_hidden() {
        assert_eq!(cursor_over_video(true, false), PointerIcon::Hidden);
        assert_eq!(cursor_over_video(true, true), PointerIcon::Default);
        assert_eq!(cursor_over_video(false, false), PointerIcon::Default);
        assert_eq!(cursor_over_video(false, true), PointerIcon::Default);
    }

    #[test]
    fn a_relative_path_opens_from_where_sergi_was_started() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(file_uri("clip.avi"), file_uri(here.join("clip.avi").to_str().unwrap()));
        assert!(file_uri("clip.avi").starts_with("file:///"));
        assert_eq!(file_uri("/a b/ç.avi"), "file:///a%20b/%C3%A7.avi");
    }
}

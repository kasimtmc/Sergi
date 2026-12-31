//! A video's edit exported by KompozR's transformer (Media3 Transformer's API, re-encoded to HEVC; HDR kept, the
//! colour table applied in it too): the edit as a composition, and its run.

use crate::platform::bridge;
use sergi_edit::video::{Look, Placement, TransitionKind, VideoEdit};
use sergi_index::MediaItem as Item;
use kompoz::media_transformer::effect::{
    Crop, Effect, OverlayEffect, Presentation, ScaleAndRotateTransformation, SingleColorLut, StaticOverlaySettings, TextOverlay, TextureOverlay,
};
// (the engine's transition by another name: the prelude's `Transition` is the animations')
use kompoz::media_transformer::{
    ChannelMixingAudioProcessor, ChannelMixingMatrix, ClippingConfiguration, Composition, ConstantSpeedProvider,
    DefaultGainProvider, EditedMediaItem, EditedMediaItemSequence, Effects, GainProcessor, ListenerFns, MediaItem,
    ProgressHolder, ProgressState, TrackLayout, TrackPlacement, Transformer, Transition as Passage,
    TransitionKind as PassageKind, VIDEO_H265,
};
use kompoz::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// On the UI thread: the edit of `item` exported and put next to it under `name`, `progress` (0..1) told as it goes.
/// The new video's id, or none.
/// `frame`: the picture's size as shown (turned), before the crop.
pub async fn export(edit: &VideoEdit, item: &Item, frame: (f32, f32), name: &str, progress: MutableState<f32>) -> Option<i64> {
    let composition = composition(edit, &crate::player::own::uri_of(&item.path), frame)
        .inspect_err(|e| crate::platform::log(&format!("export: {e}")))
        .ok()?;
    // (the cache's folder may not be there yet: a first run on Linux)
    let _ = std::fs::create_dir_all(bridge().cache_dir());
    let out = bridge().cache_dir().join("exported-video.mp4");
    let _ = std::fs::remove_file(&out);
    let finished: Rc<Cell<Option<bool>>> = Rc::default();
    let (ok, failed) = (finished.clone(), finished.clone());
    // (always HEVC: HDR10 and HLG are kept in it)
    let transformer = Transformer::Builder()
        .set_video_mime_type(VIDEO_H265)
        .add_listener(Rc::new(ListenerFns {
            on_completed: Some(Box::new(move |_, _| ok.set(Some(true)))),
            on_error: Some(Box::new(move |_, _, e| {
                crate::platform::log(&format!("export failed: {} {}", e.get_error_code_name(), e.message));
                failed.set(Some(false));
            })),
            ..Default::default()
        }))
        .build();
    transformer.start(composition, out.to_string_lossy().into_owned());
    let mut holder = ProgressHolder::default();
    while finished.get().is_none() {
        if transformer.get_progress(&mut holder) == ProgressState::Available {
            progress.set(holder.progress as f32 / 100.0);
        }
        delay(250).await;
    }
    let (item, name, file) = (item.clone(), name.to_string(), out.clone());
    let id = match finished.get() {
        Some(true) => with_context_background(Dispatchers::IO, move || async move { bridge().insert_video(&file, &item, &name) }).await,
        _ => None,
    };
    let _ = std::fs::remove_file(&out);
    id
}

/// A part's own effects: turned, cropped, coloured through its table (`tables` keeps the ones made, so parts that
/// look alike share one).
fn look_effects(look: &Look, tables: &mut Vec<(Look, SingleColorLut)>) -> Result<Vec<Effect>, String> {
    let mut video: Vec<Effect> = Vec::new();
    let turn = look.quarter_turns.rem_euclid(4) * 90;
    if turn != 0 {
        // (Media3 turns counter-clockwise)
        video.push(ScaleAndRotateTransformation::Builder().set_rotation_degrees(((360 - turn) % 360) as f32).build().into());
    }
    if let Some(r) = look.shown_crop() {
        // (normalized device coordinates: −1..1, y up)
        video.push(Crop::new(2.0 * r.x - 1.0, 2.0 * (r.x + r.w) - 1.0, 1.0 - 2.0 * (r.y + r.h), 1.0 - 2.0 * r.y).into());
    }
    if look.has_color() {
        // (the table is of the colours alone: a turn or a crop doesn't change it)
        let same = |l: &Look| (l.adjust, l.filter, l.filter_strength) == (look.adjust, look.filter, look.filter_strength);
        let table = match tables.iter().find(|(l, _)| same(l)) {
            Some((_, t)) => t.clone(),
            None => {
                let values = look.color_lut().iter().flat_map(|c| c.map(|v| v as f32 / 255.0)).collect();
                let t = SingleColorLut::from_values(sergi_edit::video::LUT_SIZE as i32, values)?;
                tables.push((*look, t.clone()));
                t
            }
        };
        video.push(table.into());
    }
    Ok(video)
}

/// A fade in over a sound's first `fade_in` ms and out over its last `fade_out` (of `length` ms), if it has any.
fn fades(fade_in: f32, fade_out: f32, length: f32) -> Option<std::sync::Arc<std::sync::Mutex<dyn kompoz::media_transformer::AudioProcessor>>> {
    let us = |ms: f32| (ms * 1000.0).round() as i64;
    let (fade_in, fade_out) = (fade_in.clamp(0.0, length), fade_out.clamp(0.0, length));
    if us(fade_in) < 2 && us(fade_out) < 2 {
        return None;
    }
    let mut gain = DefaultGainProvider::Builder(1.0);
    if us(fade_in) >= 2 {
        gain = gain.add_fade_at(0, us(fade_in), DefaultGainProvider::FADE_IN_LINEAR);
    }
    if us(fade_out) >= 2 {
        gain = gain.add_fade_at(us(length - fade_out).max(0), us(fade_out), DefaultGainProvider::FADE_OUT_LINEAR);
    }
    Some(Effects::processor(GainProcessor::new(gain.build())))
}

fn passage(t: sergi_edit::video::Transition) -> Result<Passage, String> {
    let kind = match t.kind {
        TransitionKind::Crossfade => PassageKind::Crossfade,
        TransitionKind::ToBlack => PassageKind::FadeToBlack,
        TransitionKind::SlideLeft => PassageKind::SlideLeft,
        TransitionKind::SlideRight => PassageKind::SlideRight,
    };
    Passage::new(kind, (t.length * 1000.0).round() as i64)
}

/// Whether the edit is one row of parts back to back, cut to cut, filling the picture: what the engine takes as
/// one plain sequence, its frames and times the source's.
fn is_one_row(edit: &VideoEdit) -> bool {
    let [c] = edit.channels.as_slice() else { return false };
    let mut at = 0.0f32;
    c.placement == Placement::FULL
        && c.segments.iter().all(|s| {
            let here = (s.start - at).abs() < 1.0 && s.enter.is_none() && s.leave.is_none();
            at = s.end();
            here
        })
}

/// The picture's size and each video channel's place in it, top first (as the engine counts its video sequences),
/// where the edit isn't one plain row.
pub fn layout(edit: &VideoEdit, frame: (f32, f32)) -> Option<TrackLayout> {
    if is_one_row(edit) {
        return None;
    }
    let r = edit.shown_crop().unwrap_or(Placement::FULL.rect);
    let even = |v: f32| ((v.round() as i32) & !1).max(2);
    let tracks = edit
        .channels
        .iter()
        .rev()
        .map(|c| {
            let p = c.placement.rect;
            // (a video of another shape fills its place, cut at the sides that stick out)
            TrackPlacement::new(Rect::new(p.x, p.y, p.x + p.w, p.y + p.h)).with_alpha(c.placement.alpha).with_fit(ContentScale::Crop)
        })
        .collect();
    Some(TrackLayout::new((even(frame.0 * r.w), even(frame.1 * r.h)), tracks))
}

/// The edit of the video at `source` (a path) as KompozR's composition: a sequence for each video channel, the top
/// one first (the engine draws its first sequence over the others), its parts at their starts, each a clip of its
/// video at its speed, turned, cropped and coloured as it is, coming in and leaving with its transitions, its sound
/// at the channel's level with its fades; a sequence for each sound channel; the texts over the whole at their
/// times. One row of parts back to back is one plain sequence, as before the channels.
/// `frame`: the picture's size as shown (turned), before the crop. HDR stays HDR. An error: a colour table or a
/// transition couldn't be made, or parts lie over one another.
pub fn composition(edit: &VideoEdit, source: &str, frame: (f32, f32)) -> Result<Composition, String> {
    let layout = layout(edit, frame);
    let mut tables = Vec::new();
    // (one row: clips of other shapes fill the frame of the video edited, as it comes out, cut at the sides that
    // stick out; with a layout the engine does the same for each channel in its place)
    let fitted = match (&layout, edit.channels[0].segments.iter().any(|s| s.clip != 0)) {
        (None, true) => {
            let r = edit.shown_crop().unwrap_or(Placement::FULL.rect);
            let even = |v: f32| ((v.round() as i32) & !1).max(2);
            Some(Presentation::create_for_width_and_height(even(frame.0 * r.w), even(frame.1 * r.h), Presentation::LAYOUT_SCALE_TO_FIT_WITH_CROP))
        }
        _ => None,
    };
    let mut sequences = Vec::new();
    for channel in edit.channels.iter().rev() {
        let mut items = Vec::new();
        for s in &channel.segments {
            let clip = ClippingConfiguration::Builder()
                .set_start_position_ms(s.source_in.round() as i64)
                .set_end_position_ms(s.source_out.round() as i64)
                .build();
            let mut video = look_effects(&s.look, &mut tables)?;
            if let Some(p) = &fitted {
                // (before the colours, as it was: turn, crop, fit, table)
                let at = video.iter().position(|e| matches!(e, Effect::Lut(_))).unwrap_or(video.len());
                video.insert(at, (*p).into());
            }
            let mut audio = Vec::new();
            if !channel.mute {
                if channel.level != 1.0 {
                    audio.push(volume(channel.level));
                }
                audio.extend(fades(s.fade_in, s.fade_out, s.length()));
            }
            let uri = match s.clip {
                0 => source.to_string(),
                c => crate::player::own::uri_of(&edit.clips[c - 1].path),
            };
            let mut item = EditedMediaItem::Builder(MediaItem::Builder().set_uri(uri).set_clipping_configuration(clip).build())
                .set_remove_audio(channel.mute)
                .set_effects(Effects::new(audio, video));
            if s.speed != 1.0 {
                item = item.set_speed(ConstantSpeedProvider(s.speed));
            }
            if let Some(t) = s.enter {
                item = item.set_transition_in(passage(t)?);
            }
            if let Some(t) = s.leave {
                item = item.set_transition_out(passage(t)?);
            }
            items.push(((s.start * 1000.0).round() as i64, item.build()));
        }
        if items.is_empty() {
            continue;
        }
        sequences.push(match layout {
            None => EditedMediaItemSequence::new(items.into_iter().map(|(_, i)| i).collect(), false),
            Some(_) => EditedMediaItemSequence::from_timeline(items)?,
        });
    }
    let total = edit.length();
    for channel in &edit.sounds {
        let mut items = Vec::new();
        for part in &channel.parts {
            // (a sound placed in time ends with the video: what would sound past its end is cut, a part that would
            // start there left out)
            let mut part = part.clone();
            if !channel.looped {
                let room = total - part.start;
                if room < 1.0 {
                    continue;
                }
                let out = part.source_in + room;
                part.source_out = Some(part.source_out.map_or(out, |o| o.min(out)));
            }
            let part = &part;
            let mut clip = ClippingConfiguration::Builder().set_start_position_ms(part.source_in.round() as i64);
            if let Some(out) = part.source_out {
                clip = clip.set_end_position_ms(out.round() as i64);
            }
            let mut audio = if channel.level != 1.0 { vec![volume(channel.level)] } else { Vec::new() };
            // (a looped sound is cut where the video ends: its fade out is the sequence's, there; one whose end
            // isn't known fades in only)
            let length = part.source_out.map(|out| out - part.source_in);
            let out = if channel.looped { 0.0 } else { part.fade_out };
            audio.extend(fades(part.fade_in, if length.is_some() { out } else { 0.0 }, length.unwrap_or(f32::MAX)));
            let media = MediaItem::Builder().set_uri(crate::player::own::uri_of(&part.path)).set_clipping_configuration(clip.build()).build();
            let item = EditedMediaItem::Builder(media).set_remove_video(true).set_effects(Effects::new(audio, Vec::new())).build();
            items.push(((part.start * 1000.0).round() as i64, item));
        }
        if items.is_empty() {
            continue;
        }
        sequences.push(if channel.looped {
            let fade = channel.parts.iter().map(|p| p.fade_out).fold(0.0, f32::max);
            let mut row = EditedMediaItemSequence::Builder(items.into_iter().map(|(_, i)| i).collect()).set_is_looping(true);
            if fade >= 1.0 {
                row = row.set_audio_fade_out_at_end((fade * 1000.0).round() as i64, DefaultGainProvider::FADE_OUT_LINEAR);
            }
            row.build()
        } else {
            EditedMediaItemSequence::from_timeline(items)?
        });
    }
    let mut whole = Vec::new();
    let overlays = texts(edit, frame);
    if !overlays.is_empty() {
        whole.push(OverlayEffect::new(overlays).into());
    }
    let composition = Composition::Builder(sequences).set_effects(Effects::new(Vec::new(), whole));
    Ok(match layout {
        Some(l) => composition.set_video_compositor_settings(l).build(),
        None => composition.build(),
    })
}

/// The sound scaled by `v` (0..2), whatever its channels.
fn volume(v: f32) -> std::sync::Arc<std::sync::Mutex<dyn kompoz::media_transformer::AudioProcessor>> {
    let mut mixer = ChannelMixingAudioProcessor::new();
    for channels in 1..=8 {
        mixer.put_channel_mixing_matrix(ChannelMixingMatrix::create(channels, channels).scale_by(v));
    }
    Effects::processor(mixer)
}

/// The texts as overlays of the picture as it comes out (`frame`, cropped), each at its time and place.
fn texts(edit: &VideoEdit, frame: (f32, f32)) -> Vec<TextureOverlay> {
    let crop = edit.shown_crop().map_or(1.0, |r| r.h);
    let height = frame.1 * crop;
    edit.shown_texts()
        .map(|t| {
            let at = StaticOverlaySettings::Builder().set_background_frame_anchor(2.0 * t.x - 1.0, 1.0 - 2.0 * t.y).build();
            let style = TextStyle {
                color: Color::from_argb(t.color),
                // (a size in sp is taken as the frame's pixels)
                font_size: (t.size * height).round().sp(),
                font_weight: Some(if t.bold { FontWeight::Bold } else { FontWeight::Normal }),
                background: t.plate.map_or(Color::Transparent, Color::from_argb),
                ..TextStyle::Default
            };
            TextureOverlay::from(TextOverlay::create_static_text_overlay(t.text.clone(), at).with_style(style))
                .with_time_range((t.from * 1000.0).round() as i64, (t.to * 1000.0).round() as i64)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kompoz::media_transformer::HdrMode;
    use kompoz::media_transformer::effect::OverlayKind;

    fn edit() -> VideoEdit {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(4_000.0).unwrap();
        e.channels[0].segments[1].speed = 2.0;
        e.set_in(0, 1_000.0);
        e
    }

    #[test]
    fn each_part_is_a_clip_of_the_source_at_its_speed() {
        let c = composition(&edit(), "/storage/emulated/0/DCIM/a.mp4", (1920.0, 1080.0)).unwrap();
        assert_eq!(c.hdr_mode, HdrMode::KeepHdr);
        assert_eq!(c.sequences.len(), 1);
        let items = &c.sequences[0].edited_media_items;
        assert_eq!(items.len(), 2);
        let clip = |i: usize| &items[i].media_item.clipping_configuration;
        assert_eq!((clip(0).start_position_ms, clip(0).end_position_ms), (1_000, 4_000));
        assert_eq!((clip(1).start_position_ms, clip(1).end_position_ms), (4_000, 10_000));
        assert!(items.iter().all(|i| i.media_item.uri == "/storage/emulated/0/DCIM/a.mp4" && !i.remove_audio));
        // (speed 1 and the full level: nothing to do)
        assert!(items[0].speed_provider.is_none());
        assert_eq!(items[1].speed_provider.as_ref().unwrap().get_speed(0), 2.0);
        assert!(items.iter().all(|i| i.effects.audio_processors.is_empty() && i.effects.video_effects.is_empty()));
        // one row back to back: one plain sequence, no layout, no part placed in time
        assert!(layout(&edit(), (1920.0, 1080.0)).is_none());
        assert!(items.iter().all(|i| i.timeline_start_us.is_none() && i.transition_in.is_none() && i.transition_out.is_none()));
        assert!(c.sequences[0].audio_fade_out_at_end.is_none());
    }

    #[test]
    fn the_turn_mute_and_colours_go_to_every_part() {
        let mut e = edit();
        e.set_look(|l| {
            l.quarter_turns = 1;
            l.adjust.saturation = 0.5;
        });
        e.channels[0].mute = true;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        for item in &c.sequences[0].edited_media_items {
            assert!(item.remove_audio && item.effects.audio_processors.is_empty());
            match item.effects.video_effects.as_slice() {
                // (a quarter turn clockwise: Media3 turns counter-clockwise)
                [Effect::ScaleAndRotate(t), Effect::Lut(_)] => assert_eq!(t.rotation_degrees, 270.0),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn texts_are_drawn_over_the_whole_at_their_times_and_places() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_look(|l| l.crop = Some(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 0.5 }));
        let i = e.add_text("Merhaba".into(), 1_000.0);
        e.texts[i].x = 0.25;
        e.texts[i].y = 0.75;
        e.texts[i].size = 0.1;
        let c = composition(&e, "a.mp4", (1080.0, 1920.0)).unwrap();
        let [Effect::Overlay(o)] = c.effects.video_effects.as_slice() else { panic!("{:?}", c.effects.video_effects) };
        assert_eq!(o.overlays.len(), 1);
        let t = &o.overlays[0];
        assert_eq!(t.time_range_us, Some((1_000_000, 4_000_000)));
        // (the cropped picture's quarter from the left, three quarters down; normalized device coordinates, y up)
        assert_eq!(t.settings().background_frame_anchor, (-0.5, -0.5));
        let OverlayKind::Text(text) = &t.kind else { panic!() };
        assert_eq!(text.get_text(0).text(), "Merhaba");
        // a tenth of the cropped picture's height: 96 px
        assert_eq!(text.style.font_size.value(), 96.0);
        // nothing over the picture without texts
        assert!(composition(&edit(), "a.mp4", (1080.0, 1920.0)).unwrap().effects.video_effects.is_empty());
    }

    #[test]
    fn parts_of_other_clips_read_their_own_files_all_fitted_to_one_frame() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_look(|l| l.crop = Some(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 0.5, h: 1.0 }));
        e.add_clip("/b.mp4".into(), 4_000.0);
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let items = &c.sequences[0].edited_media_items;
        assert_eq!(items[0].media_item.uri, "a.mp4");
        assert_eq!(items[1].media_item.uri, "/b.mp4");
        for item in items {
            match item.effects.video_effects.as_slice() {
                // (the cropped picture of the video edited: 960 × 1080)
                [Effect::Crop(_), Effect::Presentation(p)] => assert_eq!((p.width, p.height), (Some(960), Some(1080))),
                other => panic!("{other:?}"),
            }
        }
        // one video alone: its own size
        let c = composition(&edit(), "a.mp4", (1920.0, 1080.0)).unwrap();
        assert!(!c.sequences[0].edited_media_items[0].effects.video_effects.iter().any(|x| matches!(x, Effect::Presentation(_))));
    }

    #[test]
    fn music_is_a_second_looping_sequence_of_its_sound() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_music(Some(sergi_edit::video::Music { path: "/song.m4a".into(), volume: 0.5 }));
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        assert_eq!(c.sequences.len(), 2);
        let music = &c.sequences[1];
        assert!(music.is_looping);
        let item = &music.edited_media_items[0];
        assert_eq!(item.media_item.uri, "/song.m4a");
        assert!(item.remove_video && !item.remove_audio);
        assert_eq!(item.effects.audio_processors.len(), 1);
        // full volume: as it is
        e.set_music(Some(sergi_edit::video::Music { path: "/song.m4a".into(), volume: 1.0 }));
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        assert!(c.sequences[1].edited_media_items[0].effects.audio_processors.is_empty());
    }

    #[test]
    fn a_crop_is_cut_from_the_turned_picture() {
        let mut e = edit();
        e.set_look(|l| l.quarter_turns = 1);
        // the shown picture's right half, its middle half from top to bottom
        e.set_look(|l| l.crop = Some(sergi_edit::Rect01 { x: 0.5, y: 0.25, w: 0.5, h: 0.5 }));
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        match c.sequences[0].edited_media_items[0].effects.video_effects.as_slice() {
            // (in normalized device coordinates, y up; after the turn)
            [Effect::ScaleAndRotate(_), Effect::Crop(k)] => {
                assert_eq!((k.left, k.right, k.bottom, k.top), (0.0, 1.0, -0.5, 0.5));
            }
            other => panic!("{other:?}"),
        }
    }

    use sergi_edit::video::{Segment, SoundChannel, SoundPart, Transition};

    /// A second channel over the first: a part of another video, from 2 s, in the bottom right quarter.
    fn two_channels() -> VideoEdit {
        let mut e = VideoEdit::new(10_000.0);
        e.clips.push(sergi_edit::video::Clip { path: "/b.mp4".into(), length: 4_000.0 });
        let c = e.add_channel().unwrap();
        e.channels[c].segments.push(Segment { start: 2_000.0, ..Segment::of(1, 0.0, 4_000.0) });
        e.channels[c].placement = Placement { rect: sergi_edit::Rect01 { x: 0.5, y: 0.5, w: 0.5, h: 0.5 }, alpha: 0.8 };
        e
    }

    #[test]
    fn channels_go_to_the_engine_top_first() {
        let e = two_channels();
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let first = |i: usize| c.sequences[i].edited_media_items.iter().find(|x| !x.is_gap()).unwrap().media_item.uri.clone();
        assert_eq!((first(0).as_str(), first(1).as_str()), ("/b.mp4", "a.mp4"));
        let l = layout(&e, (1920.0, 1080.0)).unwrap();
        assert_eq!(l.output_size, (1920, 1080));
        assert_eq!(l.tracks, vec![
            TrackPlacement::new(Rect::new(0.5, 0.5, 1.0, 1.0)).with_alpha(0.8).with_fit(ContentScale::Crop),
            TrackPlacement::full_screen().with_fit(ContentScale::Crop),
        ]);
        // (the engine fills each channel's place with it, cut where it sticks out: no part is fitted by itself)
        assert!(c.sequences.iter().flat_map(|s| &s.edited_media_items).all(|i| !i.effects.video_effects.iter().any(|x| matches!(x, Effect::Presentation(_)))));
    }

    #[test]
    fn a_gap_between_parts_is_kept() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(4_000.0).unwrap();
        e.channels[0].segments[1].start = 6_000.0;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let items = &c.sequences[0].edited_media_items;
        // (the first part ends at 4 s, the second starts at 6: the engine leaves the two seconds between empty)
        let starts: Vec<_> = items.iter().map(|i| i.timeline_start_us).collect();
        assert_eq!(starts, vec![Some(0), Some(6_000_000)]);
        assert!(layout(&e, (1920.0, 1080.0)).is_some());
    }

    #[test]
    fn a_parts_transition_goes_to_its_item() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(5_000.0).unwrap();
        e.set_transition(0, 1, Some(Transition { kind: TransitionKind::ToBlack, length: 500.0 }));
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let items: Vec<_> = c.sequences[0].edited_media_items.iter().filter(|i| !i.is_gap()).collect();
        assert_eq!(items[1].transition_in, Some(Passage { kind: PassageKind::FadeToBlack, duration_us: 500_000 }));
        // it lies over the end of the part before it by its length
        assert_eq!(items[1].timeline_start_us, Some(4_500_000));
        assert!(items[0].transition_in.is_none());
    }

    #[test]
    fn a_channels_level_and_a_parts_fades_are_its_sounds_processors() {
        let mut e = VideoEdit::new(10_000.0);
        e.channels[0].level = 0.5;
        assert_eq!(composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap().sequences[0].edited_media_items[0].effects.audio_processors.len(), 1);
        e.channels[0].segments[0].fade_in = 400.0;
        e.channels[0].segments[0].fade_out = 800.0;
        assert_eq!(composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap().sequences[0].edited_media_items[0].effects.audio_processors.len(), 2);
        // muted: no sound, nothing done to it
        e.channels[0].mute = true;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let item = &c.sequences[0].edited_media_items[0];
        assert!(item.remove_audio && item.effects.audio_processors.is_empty());
    }

    #[test]
    fn looped_music_fades_out_at_the_end() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_music(Some(sergi_edit::video::Music { path: "/song.m4a".into(), volume: 1.0 }));
        e.sounds[0].parts[0].fade_out = 1_500.0;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let music = &c.sequences[1];
        assert!(music.is_looping);
        assert_eq!(music.audio_fade_out_at_end.as_ref().map(|f| f.duration_us), Some(1_500_000));
        // (the fade is the sequence's, at the video's end: the item itself has none)
        assert!(music.edited_media_items[0].effects.audio_processors.is_empty());
    }

    #[test]
    fn a_sound_channels_parts_are_placed_in_time() {
        let mut e = VideoEdit::new(10_000.0);
        let part = SoundPart { path: "/voice.m4a".into(), source_in: 1_000.0, source_out: Some(3_000.0), start: 4_000.0, fade_in: 200.0, fade_out: 0.0 };
        e.sounds.push(SoundChannel { parts: vec![part], level: 1.0, looped: false });
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        // (a sound beside the row changes nothing of the row)
        assert!(layout(&e, (1920.0, 1080.0)).is_none());
        let sound = &c.sequences[1];
        assert!(!sound.is_looping);
        let item = sound.edited_media_items.iter().find(|i| !i.is_gap()).unwrap();
        assert_eq!((item.timeline_start_us, item.remove_video), (Some(4_000_000), true));
        let clip = &item.media_item.clipping_configuration;
        assert_eq!((clip.start_position_ms, clip.end_position_ms), (1_000, 3_000));
        assert_eq!(item.effects.audio_processors.len(), 1);
    }

    #[test]
    fn a_sound_ends_with_the_video() {
        let mut e = VideoEdit::new(10_000.0);
        e.add_sound(None, "/long.mp3".into(), 60_000.0, 4_000.0).unwrap();
        e.add_sound(None, "/late.mp3".into(), 5_000.0, 0.0).unwrap();
        e.sounds[1].parts[0].start = 12_000.0;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        assert_eq!(c.sequences.len(), 2, "the video and one sound: the one past the end left out");
        let item = c.sequences[1].edited_media_items.iter().find(|i| !i.is_gap()).unwrap();
        let clip = &item.media_item.clipping_configuration;
        assert_eq!((clip.start_position_ms, clip.end_position_ms), (0, 6_000));
    }

    #[test]
    fn equal_looks_share_one_colour_table() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(5_000.0).unwrap();
        e.set_look(|l| l.filter = Some(sergi_edit::Filter::Mono));
        // (turned alone: the same colours)
        e.channels[0].segments[1].look.quarter_turns = 1;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let table = |i: usize| match c.sequences[0].edited_media_items[i].effects.video_effects.last() {
            Some(Effect::Lut(l)) => l.lut.clone(),
            other => panic!("{other:?}"),
        };
        assert!(std::sync::Arc::ptr_eq(&table(0), &table(1)));
        // another strength: its own table
        e.channels[0].segments[1].look.filter_strength = 0.5;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        let table = |i: usize| match c.sequences[0].edited_media_items[i].effects.video_effects.last() {
            Some(Effect::Lut(l)) => l.lut.clone(),
            other => panic!("{other:?}"),
        };
        assert!(!std::sync::Arc::ptr_eq(&table(0), &table(1)));
    }
}

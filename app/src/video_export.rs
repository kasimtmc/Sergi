//! A video's edit exported by KompozR's transformer (Media3 Transformer's API, re-encoded to HEVC; HDR kept, the
//! colour table applied in it too): the edit as a composition, and its run.

use crate::platform::bridge;
use sergi_edit::video::VideoEdit;
use sergi_index::MediaItem as Item;
use kompoz::media_transformer::effect::{
    Crop, Effect, OverlayEffect, Presentation, ScaleAndRotateTransformation, SingleColorLut, StaticOverlaySettings, TextOverlay, TextureOverlay,
};
use kompoz::media_transformer::{
    ChannelMixingAudioProcessor, ChannelMixingMatrix, ClippingConfiguration, Composition, ConstantSpeedProvider,
    EditedMediaItem, EditedMediaItemSequence, Effects, ListenerFns, MediaItem, ProgressHolder, ProgressState,
    Transformer, VIDEO_H265,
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

/// The edit of the video at `source` (a path) as KompozR's composition: its parts one after another, each a clip of
/// the source at its speed and volume, all turned, muted and coloured alike, the texts over the whole at their times.
/// `frame`: the picture's size as shown (turned), before the crop. HDR stays HDR. An error: the colour table couldn't
/// be made.
pub fn composition(edit: &VideoEdit, source: &str, frame: (f32, f32)) -> Result<Composition, String> {
    let mut video: Vec<Effect> = Vec::new();
    let turn = edit.quarter_turns.rem_euclid(4) * 90;
    if turn != 0 {
        // (Media3 turns counter-clockwise)
        video.push(ScaleAndRotateTransformation::Builder().set_rotation_degrees(((360 - turn) % 360) as f32).build().into());
    }
    if let Some(r) = edit.shown_crop() {
        // (normalized device coordinates: −1..1, y up)
        video.push(Crop::new(2.0 * r.x - 1.0, 2.0 * (r.x + r.w) - 1.0, 1.0 - 2.0 * (r.y + r.h), 1.0 - 2.0 * r.y).into());
    }
    if edit.segments.iter().any(|s| s.clip != 0) {
        // (clips of other sizes fitted into the frame of the video edited, as it comes out)
        let r = edit.shown_crop().unwrap_or(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
        let even = |v: f32| ((v.round() as i32) & !1).max(2);
        video.push(Presentation::create_for_width_and_height(even(frame.0 * r.w), even(frame.1 * r.h), Presentation::LAYOUT_SCALE_TO_FIT).into());
    }
    if edit.has_color() {
        video.push(SingleColorLut::create_from_cube_text(&edit.color_cube())?.into());
    }
    let items = edit
        .segments
        .iter()
        .map(|s| {
            let clip = ClippingConfiguration::Builder()
                .set_start_position_ms(s.source_in.round() as i64)
                .set_end_position_ms(s.source_out.round() as i64)
                .build();
            let mut audio = Vec::new();
            if !edit.mute && s.volume != 1.0 {
                audio.push(volume(s.volume));
            }
            let uri = match s.clip {
                0 => source.to_string(),
                c => crate::player::own::uri_of(&edit.clips[c - 1].path),
            };
            let item = EditedMediaItem::Builder(MediaItem::Builder().set_uri(uri).set_clipping_configuration(clip).build())
                .set_remove_audio(edit.mute)
                .set_effects(Effects::new(audio, video.clone()));
            if s.speed != 1.0 { item.set_speed(ConstantSpeedProvider(s.speed)) } else { item }.build()
        })
        .collect();
    let mut sequences = vec![EditedMediaItemSequence::new(items, false)];
    if let Some(m) = &edit.music {
        // (looped under the whole while it is shorter, cut at its end)
        let audio = if m.volume != 1.0 { vec![volume(m.volume)] } else { Vec::new() };
        let song = EditedMediaItem::Builder(MediaItem::Builder().set_uri(crate::player::own::uri_of(&m.path)).build())
            .set_remove_video(true)
            .set_effects(Effects::new(audio, Vec::new()))
            .build();
        sequences.push(EditedMediaItemSequence::new(vec![song], true));
    }
    let mut whole = Vec::new();
    let overlays = texts(edit, frame);
    if !overlays.is_empty() {
        whole.push(OverlayEffect::new(overlays).into());
    }
    Ok(Composition::Builder(sequences).set_effects(Effects::new(Vec::new(), whole)).build())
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
        e.segments[1].speed = 2.0;
        e.segments[1].volume = 0.5;
        e.set_in(0, 1_000.0);
        e
    }

    #[test]
    fn each_part_is_a_clip_of_the_source_at_its_speed_and_volume() {
        let c = composition(&edit(), "/storage/emulated/0/DCIM/a.mp4", (1920.0, 1080.0)).unwrap();
        assert_eq!(c.hdr_mode, HdrMode::KeepHdr);
        assert_eq!(c.sequences.len(), 1);
        let items = &c.sequences[0].edited_media_items;
        assert_eq!(items.len(), 2);
        let clip = |i: usize| &items[i].media_item.clipping_configuration;
        assert_eq!((clip(0).start_position_ms, clip(0).end_position_ms), (1_000, 4_000));
        assert_eq!((clip(1).start_position_ms, clip(1).end_position_ms), (4_000, 10_000));
        assert!(items.iter().all(|i| i.media_item.uri == "/storage/emulated/0/DCIM/a.mp4" && !i.remove_audio));
        // (speed 1 and full volume: nothing to do)
        assert!(items[0].speed_provider.is_none() && items[0].effects.audio_processors.is_empty());
        assert_eq!(items[1].speed_provider.as_ref().unwrap().get_speed(0), 2.0);
        assert_eq!(items[1].effects.audio_processors.len(), 1);
        assert!(items.iter().all(|i| i.effects.video_effects.is_empty()));
    }

    #[test]
    fn the_turn_mute_and_colours_go_to_every_part() {
        let mut e = edit();
        e.quarter_turns = 1;
        e.mute = true;
        e.adjust.saturation = 0.5;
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
        e.crop = Some(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 0.5 });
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
        e.crop = Some(sergi_edit::Rect01 { x: 0.0, y: 0.0, w: 0.5, h: 1.0 });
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
        e.music = Some(sergi_edit::video::Music { path: "/song.m4a".into(), volume: 0.5 });
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        assert_eq!(c.sequences.len(), 2);
        let music = &c.sequences[1];
        assert!(music.is_looping);
        let item = &music.edited_media_items[0];
        assert_eq!(item.media_item.uri, "/song.m4a");
        assert!(item.remove_video && !item.remove_audio);
        assert_eq!(item.effects.audio_processors.len(), 1);
        // full volume: as it is
        e.music.as_mut().unwrap().volume = 1.0;
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        assert!(c.sequences[1].edited_media_items[0].effects.audio_processors.is_empty());
    }

    #[test]
    fn a_crop_is_cut_from_the_turned_picture() {
        let mut e = edit();
        e.quarter_turns = 1;
        // the shown picture's right half, its middle half from top to bottom
        e.crop = Some(sergi_edit::Rect01 { x: 0.5, y: 0.25, w: 0.5, h: 0.5 });
        let c = composition(&e, "a.mp4", (1920.0, 1080.0)).unwrap();
        match c.sequences[0].edited_media_items[0].effects.video_effects.as_slice() {
            // (in normalized device coordinates, y up; after the turn)
            [Effect::ScaleAndRotate(_), Effect::Crop(k)] => {
                assert_eq!((k.left, k.right, k.bottom, k.top), (0.0, 1.0, -0.5, 0.5));
            }
            other => panic!("{other:?}"),
        }
    }
}

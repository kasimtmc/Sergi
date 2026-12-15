//! The player's sheet of audio tracks and subtitles (and "add a subtitle file").

use crate::Res;
use crate::player::engine::Engine;
use kompoz::prelude::*;
use plyg_mpv::player::{Track, Tracks};
use std::rc::Rc;

fn label(t: &Track) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(t.title.clone());
    parts.extend(t.lang.clone().map(|l| l.to_uppercase()));
    parts.extend(t.codec.clone());
    parts.join(" · ")
}

#[kompozable]
pub fn TrackSheet(player: Rc<dyn Engine>, tracks: Tracks, on_dismiss: Rc<dyn Fn()>) {
    let picker = remember_file_picker_launcher(
        r#type = FileKitType::File(["srt", "ass", "ssa", "vtt", "sub"]),
        on_result = |file: Option<PlatformFile>| {
            if let Some(file) = file {
                player.add_subtitle(&file.path());
            }
        },
    );
    crate::ui::glass::GlassSheet(
        on_dismiss,
        content = move || {
            Column(
                modifier = Modifier.fill_max_width().padding_sides(start = 24.dp(), end = 24.dp(), bottom = 32.dp()),
                content = || {
                    if !tracks.audio.is_empty() {
                        Text(string_resource(Res::string::audio()), style = MaterialTheme::typography().title_small);
                        for (n, t) in tracks.audio.iter().enumerate() {
                            let (p, id) = (player.clone(), t.id);
                            let name = { let l = label(t); if l.is_empty() { string_resource_formatted(Res::string::track_n(), &[&(n as i32 + 1)]) } else { l } };
                            TrackRow(name, t.selected, Rc::new(move || p.set_audio(id)));
                        }
                    }
                    Text(string_resource(Res::string::subtitles()), style = MaterialTheme::typography().title_small, modifier = Modifier.padding_sides(top = 12.dp()));
                    let p = player.clone();
                    let none_selected = !tracks.subtitles.iter().any(|t| t.selected);
                    TrackRow(string_resource(Res::string::subtitles_off()), none_selected, Rc::new(move || p.set_subtitle(None)));
                    for (n, t) in tracks.subtitles.iter().enumerate() {
                        let (p, id) = (player.clone(), t.id);
                        let name = { let l = label(t); if l.is_empty() { string_resource_formatted(Res::string::track_n(), &[&(n as i32 + 1)]) } else { l } };
                        TrackRow(name, t.selected, Rc::new(move || p.set_subtitle(Some(id))));
                    }
                    TextButton(
                        on_click = || picker.launch(),
                        content = || Text(string_resource(Res::string::add_subtitle_file())),
                    );
                },
            );
        },
    );
}

#[kompozable]
fn TrackRow(name: String, selected: bool, on_click: Rc<dyn Fn()>) {
    Row(
        modifier = Modifier.fill_max_width().clickable(on_click = move || on_click()).padding_hv(0.dp(), 6.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            RadioButton(selected = selected, on_click = None);
            Text(name.clone(), modifier = Modifier.padding_sides(start = 8.dp()));
        },
    );
}

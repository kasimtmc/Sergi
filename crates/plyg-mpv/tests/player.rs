use plyg_mpv::player::*;
use plyg_mpv::{Event, Node, PropValue};

fn changed(name: &str, value: PropValue) -> Event {
    Event::PropertyChanged { name: name.into(), value }
}

fn track(id: i64, kind: &str, extra: &[(&str, Node)]) -> Node {
    let mut m = vec![("id".to_string(), Node::Int(id)), ("type".to_string(), Node::Str(kind.into()))];
    m.extend(extra.iter().map(|(k, v)| (k.to_string(), v.clone())));
    Node::Map(m)
}

#[test]
fn apply_time_pos_and_duration() {
    let mut s = PlayerState::default();
    s.apply(&changed("duration", PropValue::Double(125.5)));
    s.apply(&changed("time-pos", PropValue::Double(10.25)));
    s.apply(&changed("pause", PropValue::Flag(true)));
    assert_eq!((s.position_ms, s.duration_ms, s.paused), (10_250, 125_500, true));
}

#[test]
fn tracks_from_track_list_node() {
    let mut s = PlayerState::default();
    let list = Node::Array(vec![
        track(1, "video", &[("selected", Node::Flag(true))]),
        track(1, "audio", &[("lang", Node::Str("tur".into())), ("codec", Node::Str("ac3".into())), ("selected", Node::Flag(true))]),
        track(2, "audio", &[("lang", Node::Str("eng".into())), ("title", Node::Str("Director".into()))]),
        track(1, "sub", &[("lang", Node::Str("tur".into())), ("external", Node::Flag(true))]),
    ]);
    s.apply(&changed("track-list", PropValue::Node(list)));
    assert_eq!(s.tracks.audio.len(), 2);
    assert_eq!(s.tracks.audio[0], Track { id: 1, title: None, lang: Some("tur".into()), codec: Some("ac3".into()), selected: true, external: false });
    assert_eq!(s.tracks.audio[1].title.as_deref(), Some("Director"));
    assert!(!s.tracks.audio[1].selected);
    assert_eq!(s.tracks.subtitles.len(), 1);
    assert!(s.tracks.subtitles[0].external);
}

#[test]
fn tracks_none() {
    let mut s = PlayerState::default();
    s.apply(&changed("track-list", PropValue::Node(Node::Array(vec![track(1, "video", &[])]))));
    assert!(s.tracks.audio.is_empty() && s.tracks.subtitles.is_empty());
}

#[test]
fn video_size_from_video_params() {
    let mut s = PlayerState::default();
    let params = Node::Map(vec![
        ("dw".into(), Node::Int(1920)),
        ("dh".into(), Node::Int(1080)),
        ("rotate".into(), Node::Int(90)),
    ]);
    s.apply(&changed("video-params", PropValue::Node(params)));
    assert_eq!(s.video_size, (1920, 1080));
    assert_eq!(s.rotation, 90);
    assert!(s.is_portrait()); // turned a quarter: shown tall
}

#[test]
fn ended_on_eof_reached() {
    let mut s = PlayerState::default();
    s.apply(&changed("eof-reached", PropValue::Flag(true)));
    assert!(s.ended);
    s.apply(&changed("eof-reached", PropValue::Flag(false)));
    assert!(!s.ended);
}

#[test]
fn error_on_end_file_with_error() {
    let mut s = PlayerState::default();
    s.apply(&Event::EndFile { error: Some("unrecognized file format".into()) });
    assert_eq!(s.error.as_deref(), Some("unrecognized file format"));
}

#[test]
fn seek_drag_full_width_is_90s() {
    assert_eq!(seek_from_drag(1000.0, 1000.0, 3_600_000), 90_000);
    assert_eq!(seek_from_drag(-500.0, 1000.0, 3_600_000), -45_000);
}

#[test]
fn seek_drag_short_video_is_its_length() {
    assert_eq!(seek_from_drag(1000.0, 1000.0, 30_000), 30_000);
}

#[test]
fn level_drag_clamps() {
    // up the whole height: from 0.5 to the top
    assert_eq!(level_from_drag(0.5, -2000.0, 1000.0), 1.0);
    assert_eq!(level_from_drag(0.5, 2000.0, 1000.0), 0.0);
    assert!((level_from_drag(0.5, -100.0, 1000.0) - 0.6).abs() < 1e-6);
}

#[test]
fn speeds_and_next_speed() {
    assert_eq!(SPEEDS, [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0]);
    assert_eq!(next_speed(1.0), 1.25);
    assert_eq!(next_speed(4.0), 0.25);
}

#[test]
fn another_file_forgets_the_last_ones_position() {
    let mut s = PlayerState::default();
    s.apply(&changed("path", PropValue::Str("/a.mp4".into())));
    s.apply(&changed("time-pos", PropValue::Double(8.0)));
    assert_eq!((s.path.as_deref(), s.position_ms), (Some("/a.mp4"), 8_000));
    // (its position is not known until the new file says it)
    s.apply(&changed("path", PropValue::Str("/b.mp4".into())));
    assert_eq!((s.path.as_deref(), s.position_ms), (Some("/b.mp4"), -1));
    s.apply(&changed("time-pos", PropValue::Double(2.0)));
    assert_eq!(s.position_ms, 2_000);
}

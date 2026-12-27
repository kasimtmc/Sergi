//! Linux: the player's mpv is KompozR's (kompoz-mpv), whose render API draws the picture inside the window; its
//! events read into the same state the phone's mpv (plyg-mpv) gives the screen.

use kompoz::coroutines::{AsFlow, CoroutineContext, CoroutineScope, CoroutineStart, Dispatcher};
use kompoz::runtime::named_args;
use kompoz::mpv::{MpvEndFileReason, MpvEvent, MpvEventKind, MpvNode, MpvPlayerState, create_mpv_player_state};
use kompoz::prelude::MutableState;
use plyg_mpv::player::{OBSERVED, PlayerState};
use plyg_mpv::{Event, MpvError, Node, PropValue};
use std::cell::RefCell;
use std::rc::Rc;

/// KompozR's mpv with `options`, its events read into `out` by coroutines of the UI thread's (the scope given back,
/// cancelled with it). An error: no libmpv here, or no UI thread.
pub fn start(options: &[(&'static str, String)], out: MutableState<PlayerState>) -> Result<(MpvPlayerState, CoroutineScope), MpvError> {
    let mpv = create_mpv_player_state();
    if let Some(e) = mpv.error() {
        mpv.dispose();
        return Err(MpvError(e.message()));
    }
    // (Sergi's options, set as properties: KompozR's own stay where Sergi has none)
    for (name, value) in options {
        if !mpv.set_property_string(name, value) {
            crate::platform::log(&format!("mpv: {name}={value} not taken"));
            mpv.clear_error();
        }
    }
    let Some(ui) = Dispatcher::try_main() else {
        mpv.dispose();
        return Err(MpvError("mpv's player needs the UI thread".into()));
    };
    if let Some(m) = mpv.mpv() {
        let _ = m.request_log_messages("warn");
    }
    let state = Rc::new(RefCell::new(PlayerState::default()));
    let scope = CoroutineScope::new_supervisor(&ui, CoroutineContext::new());
    let (s, o) = (state.clone(), out.clone());
    let events = mpv.events();
    // (subscribed at once, before anything is opened: a SharedFlow keeps nothing for a collector that comes later)
    named_args!(scope.launch(
        start = CoroutineStart::UNDISPATCHED,
        async move { events.as_flow().collect(move |e| match event_of(&e) {
            Some(Event::Log { prefix, level, text }) => crate::platform::log(&format!("mpv [{prefix}] {level}: {text}")),
            Some(event) => {
                s.borrow_mut().apply(&event);
                o.set(s.borrow().clone());
            }
            None => {}
        }).await }
    ));
    // (each observed from now on, its value now read in)
    for name in OBSERVED {
        let value = value_of(&mpv.property(name));
        state.borrow_mut().apply(&Event::PropertyChanged { name: name.to_string(), value });
    }
    out.set(state.borrow().clone());
    Ok((mpv, scope))
}

fn node_of(n: &MpvNode) -> Node {
    match n {
        MpvNode::String(s) => Node::Str(s.clone()),
        MpvNode::Flag(b) => Node::Flag(*b),
        MpvNode::Int64(i) => Node::Int(*i),
        MpvNode::Double(d) => Node::Double(*d),
        MpvNode::Array(list) => Node::Array(list.iter().map(node_of).collect()),
        MpvNode::Map(map) => Node::Map(map.iter().map(|(k, v)| (k.clone(), node_of(v))).collect()),
        MpvNode::None | MpvNode::ByteArray(_) => Node::None,
    }
}

fn value_of(n: &MpvNode) -> PropValue {
    match n {
        MpvNode::String(s) => PropValue::Str(s.clone()),
        MpvNode::Flag(b) => PropValue::Flag(*b),
        MpvNode::Int64(i) => PropValue::Int(*i),
        MpvNode::Double(d) => PropValue::Double(*d),
        MpvNode::Array(_) | MpvNode::Map(_) => PropValue::Node(node_of(n)),
        MpvNode::None | MpvNode::ByteArray(_) => PropValue::None,
    }
}

/// An event of KompozR's mpv as the phone's mpv gives it (none: one the player's state doesn't read).
pub fn event_of(e: &MpvEvent) -> Option<Event> {
    Some(match e.kind {
        MpvEventKind::PropertyChange => Event::PropertyChanged { name: e.name.clone(), value: value_of(&e.value) },
        MpvEventKind::FileLoaded => Event::FileLoaded,
        MpvEventKind::EndFile => Event::EndFile {
            error: (e.reason == MpvEndFileReason::Error)
                .then(|| e.error.as_ref().map_or_else(|| "mpv couldn't play it".to_string(), |e| e.message())),
        },
        MpvEventKind::VideoReconfig => Event::VideoReconfig,
        MpvEventKind::PlaybackRestart => Event::PlaybackRestart,
        MpvEventKind::LogMessage => Event::Log { prefix: e.name.clone(), level: e.level.clone(), text: e.text.trim_end().to_string() },
        MpvEventKind::Shutdown => Event::Shutdown,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(name: &str, value: MpvNode) -> MpvEvent {
        MpvEvent { kind: MpvEventKind::PropertyChange, name: name.into(), value, ..Default::default() }
    }

    #[test]
    fn a_changed_property_reads_as_the_phones_mpv_gives_it() {
        assert!(matches!(event_of(&changed("time-pos", MpvNode::Double(1.5))),
            Some(Event::PropertyChanged { name, value: PropValue::Double(v) }) if name == "time-pos" && v == 1.5));
        assert!(matches!(event_of(&changed("pause", MpvNode::Flag(true))),
            Some(Event::PropertyChanged { value: PropValue::Flag(true), .. })));
        assert!(matches!(event_of(&changed("path", MpvNode::String("/a.avi".into()))),
            Some(Event::PropertyChanged { value: PropValue::Str(p), .. }) if p == "/a.avi"));
        assert!(matches!(event_of(&changed("duration", MpvNode::None)), Some(Event::PropertyChanged { value: PropValue::None, .. })));
        let tracks = MpvNode::Array(vec![MpvNode::Map(vec![
            ("id".into(), MpvNode::Int64(2)),
            ("type".into(), MpvNode::String("audio".into())),
            ("default".into(), MpvNode::Flag(true)),
        ])]);
        let Some(Event::PropertyChanged { value: PropValue::Node(node), .. }) = event_of(&changed("track-list", tracks)) else {
            panic!("a list")
        };
        let Node::Array(list) = node else { panic!("an array") };
        assert_eq!(list[0].get("id").and_then(Node::as_int), Some(2));
        assert_eq!(list[0].get("type").and_then(Node::as_str), Some("audio"));
        assert_eq!(list[0].get("default").and_then(Node::as_bool), Some(true));
    }

    #[test]
    fn a_file_that_failed_says_why_and_one_that_ended_doesnt() {
        let failed = MpvEvent {
            kind: MpvEventKind::EndFile,
            reason: MpvEndFileReason::Error,
            error: Some(kompoz::mpv::MpvError::Api { code: -13, message: "loading failed".into() }),
            ..Default::default()
        };
        assert!(matches!(event_of(&failed), Some(Event::EndFile { error: Some(e) }) if e.contains("loading failed")));
        let ended = MpvEvent { kind: MpvEventKind::EndFile, reason: MpvEndFileReason::Eof, ..Default::default() };
        assert!(matches!(event_of(&ended), Some(Event::EndFile { error: None })));
    }

    #[test]
    fn the_other_events() {
        let of = |kind| event_of(&MpvEvent { kind, ..Default::default() });
        assert!(matches!(of(MpvEventKind::FileLoaded), Some(Event::FileLoaded)));
        assert!(matches!(of(MpvEventKind::PlaybackRestart), Some(Event::PlaybackRestart)));
        assert!(matches!(of(MpvEventKind::VideoReconfig), Some(Event::VideoReconfig)));
        assert!(matches!(of(MpvEventKind::Shutdown), Some(Event::Shutdown)));
        assert!(of(MpvEventKind::Seek).is_none());
        let log = MpvEvent { kind: MpvEventKind::LogMessage, name: "vo".into(), level: "warn".into(), text: "slow".into(), ..Default::default() };
        assert!(matches!(event_of(&log), Some(Event::Log { prefix, level, text }) if prefix == "vo" && level == "warn" && text == "slow"));
    }
}

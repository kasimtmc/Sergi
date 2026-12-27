//! Linux: the player's mpv is KompozR's, whose picture is drawn in the window; the screen reads its state as it reads
//! the phone's mpv. One test, since a process has one UI thread. Skipped where libmpv isn't installed.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::player::Player;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A clip of a red second, then a blue one (160 × 90, made with ffmpeg's colour source).
const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

#[test]
fn the_desktop_player_plays_and_draws_on_kompozrs_mpv() {
    if !kompoz::mpv::is_mpv_available() {
        eprintln!("libmpv isn't installed: skipped");
        return;
    }
    let rule = KompozTestRule::empty();
    // (opened at once, as the video editor does: what mpv says first is read too)
    let player = Rc::new(rule.run_on_idle(|| {
        let p = Player::new().expect("KompozR's mpv");
        p.set_mute(true);
        p.open(CLIP);
        p
    }));
    let window = player.window().expect("its picture KompozR's to draw");
    let shown = window.clone();
    rule.set_content(kompozable_lambda!(move || {
        kompoz::mpv::MpvPlayer(shown.clone(), modifier = Modifier.fill_max_size());
    }));
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "{what}");
            rule.wait_for_idle();
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("loaded", &|| player.state.get().loaded);
    until("its length and size read", &|| player.state.get().duration_ms > 1500 && player.state.get().video_size == (160, 90));
    assert_eq!(player.state.get().path.as_deref(), Some(CLIP));
    assert_eq!(player.opened(), (Some(CLIP.to_string()), true));
    // (off screen here: OpenGL, read back or into dmabufs)
    until("its picture drawn in the window", &|| !window.video_output().is_empty());
    assert_eq!(window.error(), None);

    // the controls reach it
    player.pause();
    until("paused", &|| player.state.get().paused);
    player.seek_to(1500);
    until("at 1.5 s", &|| (player.state.get().position_ms - 1500).abs() < 100);
    player.set_speed(2.0);
    until("twice as fast", &|| player.state.get().speed == 2.0);
    player.stop();
}

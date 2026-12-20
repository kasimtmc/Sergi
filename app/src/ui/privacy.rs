//! The app blurred as it leaves the front, so the recent apps show nothing of what is in it (a setting). Not under what
//! Sergi opened itself (a delete's question, the share sheet): the photo it is about stays readable there, and the
//! platform leaves the window's picture out of the recent apps meanwhile.

use crate::platform::bridge;
use kompoz::prelude::*;
use std::sync::OnceLock;

/// How long another app may be in front with this one still running before it counts as a floating window over it.
/// (the recent apps stop it within about two seconds)
const FLOATING_MS: u64 = 3000;

fn away() -> &'static MutableState<bool> {
    static STATE: OnceLock<MutableState<bool>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(false))
}

/// mpv's surfaces on screen, which no blur reaches.
fn surface_count() -> &'static MutableState<i32> {
    static STATE: OnceLock<MutableState<i32>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(0))
}

pub fn surfaces(change: i32) {
    surface_count().set(surface_count().get() + change);
}

/// The app came to the front or left it.
pub fn front_changed(front: bool) {
    away().set(!front && crate::settings::get().blur_recents && !bridge().system_screen_open());
}

#[kompozable]
pub fn Private(content: std::rc::Rc<dyn Fn()>) {
    LifecycleEventEffect(LifecycleEvent::OnPause, on_event = || front_changed(false));
    LifecycleEventEffect(LifecycleEvent::OnResume, on_event = || front_changed(true));
    let lifecycle = LocalLifecycleOwner.current().lifecycle();
    LaunchedEffect(away().get(), async move {
        if away().get() {
            delay(FLOATING_MS).await;
            if lifecycle.current_state() == LifecycleState::Resumed {
                away().set(false);
            }
        }
    });
    // (picture-in-picture plays on in the back)
    let hide = away().get() && !remember_is_in_pip_mode();
    Box(
        modifier = if hide { Modifier.fill_max_size().blur(48.dp()) } else { Modifier.fill_max_size() },
        content = move || content(),
    );
    if hide {
        let cover = if surface_count().get() > 0 { 1.0 } else { 0.45 };
        Box(modifier = Modifier.fill_max_size().background(Color::Black.copy(alpha = cover)));
    }
}

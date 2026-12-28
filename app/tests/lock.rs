//! The hidden albums behind the phone's own lock (KompozR's authentication prompt), and the window kept out of
//! screenshots while they are open: one test, since the app's state is one for the process.

use sergi::settings::{self, LockWith};
use sergi::{lock, vault};
use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use kompoz::ui::authentication::{
    AllowedAuthenticators, AuthenticationAnswer, AuthenticationAvailability, AuthenticationCancel,
    AuthenticationFailure, AuthenticationRequest, AuthenticationResult, PlatformAuthentication,
    set_authentication_backend,
};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The system's prompt: what comes of it, the test's.
struct Prompt {
    answer: Mutex<AuthenticationResult>,
    asked: AtomicU32,
}

impl PlatformAuthentication for Prompt {
    fn availability(
        &self,
        _allowed: AllowedAuthenticators,
        answer: AuthenticationAnswer<AuthenticationAvailability>,
    ) {
        answer.give(AuthenticationAvailability::Available);
    }

    fn authenticate(
        &self,
        request: &AuthenticationRequest,
        answer: AuthenticationAnswer<AuthenticationResult>,
    ) -> Option<AuthenticationCancel> {
        assert_eq!(request.title, "Unlock");
        assert_eq!(request.allowed_authenticators, AllowedAuthenticators::BiometricOrDeviceCredential);
        self.asked.fetch_add(1, Ordering::SeqCst);
        answer.give(self.answer.lock().unwrap().clone());
        None
    }
}

#[kompozable]
fn Hidden() {
    lock::Watch();
    sergi::ui::hidden::KeepSecret();
    if vault::area() == vault::Area::Asking {
        sergi::ui::hidden::LockScreen(Rc::new(vault::leave));
    }
}

#[test]
fn the_phone_lock_opens_the_hidden_albums() {
    let home = std::env::temp_dir().join(format!("sergi-lock-{}", std::process::id()));
    std::fs::create_dir_all(home.join("pics")).unwrap();
    // SAFETY: the only test of this process, before any other thread reads them.
    unsafe {
        std::env::set_var("SERGI_DIR", home.join("pics"));
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
    }
    settings::change(|s| {
        s.lock = true;
        s.lock_with = LockWith::Phone;
    });
    let rule = KompozTestRule::empty();
    let prompt = Arc::new(Prompt {
        answer: Mutex::new(AuthenticationResult::failed(AuthenticationFailure::NotRecognized, "")),
        asked: AtomicU32::new(0),
    });
    set_authentication_backend(Some(prompt.clone()));
    rule.set_content(kompozable_lambda!(|| Hidden()));
    rule.wait_for_idle();
    assert!(lock::ready(), "the system says its lock can be asked for");
    assert_eq!(vault::guard(), vault::Guard::Phone);
    assert!(!rule.host().secure_window());

    // asked by itself as the lock shows; not given: still locked, and kept out of screenshots
    vault::enter();
    rule.wait_for_idle();
    assert_eq!(prompt.asked.load(Ordering::SeqCst), 1);
    assert_eq!(vault::area(), vault::Area::Asking);
    assert!(rule.host().secure_window());

    // given by the button
    *prompt.answer.lock().unwrap() = AuthenticationResult::Succeeded;
    rule.on_node_with_text("Unlock").perform_click();
    rule.wait_for_idle();
    assert_eq!(prompt.asked.load(Ordering::SeqCst), 2);
    assert_eq!(vault::area(), vault::Area::Open);
    assert!(rule.host().secure_window());

    vault::leave();
    rule.wait_for_idle();
    assert!(!rule.host().secure_window());
    let _ = std::fs::remove_dir_all(&home);
}

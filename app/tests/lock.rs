//! The hidden albums behind the phone's own lock (KompozR's authentication prompt), and the window kept out of
//! screenshots while they are open: one test, since the app's state is one for the process.

use gallery::settings::{self, LockWith};
use gallery::{lock, vault};
use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use kompoz::ui::authentication::{
    AllowedAuthenticators, AuthenticationAnswer, AuthenticationAvailability, AuthenticationCancel,
    AuthenticationFailure, AuthenticationRequest, AuthenticationResult,
};
use kompoz::ui::platform::PlatformCallbacks;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The system's prompt: what comes of it, the test's.
struct Prompt {
    answer: RefCell<AuthenticationResult>,
    asked: Cell<u32>,
}

impl PlatformCallbacks for Prompt {
    fn authentication_availability(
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
        self.asked.set(self.asked.get() + 1);
        answer.give(self.answer.borrow().clone());
        None
    }
}

#[kompozable]
fn Hidden() {
    lock::Watch();
    gallery::ui::hidden::KeepSecret();
    if vault::area() == vault::Area::Asking {
        gallery::ui::hidden::LockScreen(Rc::new(vault::leave));
    }
}

#[test]
fn the_phone_lock_opens_the_hidden_albums() {
    let home = std::env::temp_dir().join(format!("gallery-lock-{}", std::process::id()));
    std::fs::create_dir_all(home.join("pics")).unwrap();
    // SAFETY: the only test of this process, before any other thread reads them.
    unsafe {
        std::env::set_var("GALLERY_DIR", home.join("pics"));
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
    }
    settings::change(|s| {
        s.lock = true;
        s.lock_with = LockWith::Phone;
    });
    let rule = KompozTestRule::empty();
    let prompt = Rc::new(Prompt {
        answer: RefCell::new(AuthenticationResult::failed(AuthenticationFailure::NotRecognized, "")),
        asked: Cell::new(0),
    });
    rule.host().set_callbacks(prompt.clone());
    rule.set_content(kompozable_lambda!(|| Hidden()));
    rule.wait_for_idle();
    assert!(lock::ready(), "the system says its lock can be asked for");
    assert_eq!(vault::guard(), vault::Guard::Phone);
    assert!(!rule.host().secure_window());

    // asked by itself as the lock shows; not given: still locked, and kept out of screenshots
    vault::enter();
    rule.wait_for_idle();
    assert_eq!(prompt.asked.get(), 1);
    assert_eq!(vault::area(), vault::Area::Asking);
    assert!(rule.host().secure_window());

    // given by the button
    prompt.answer.replace(AuthenticationResult::Succeeded);
    rule.on_node_with_text("Unlock").perform_click();
    rule.wait_for_idle();
    assert_eq!(prompt.asked.get(), 2);
    assert_eq!(vault::area(), vault::Area::Open);
    assert!(rule.host().secure_window());

    vault::leave();
    rule.wait_for_idle();
    assert!(!rule.host().secure_window());
    let _ = std::fs::remove_dir_all(&home);
}

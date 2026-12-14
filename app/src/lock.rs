//! The system's own lock for the hidden albums (the phone's fingerprint, face, PIN, pattern or password): KompozR's
//! authentication prompt. Whether it can be asked for is learnt as the app comes to the front ([`Watch`]) and kept,
//! since the vault decides by it outside the UI.

use kompoz::prelude::*;
use kompoz::ui::authentication::{AllowedAuthenticators, AuthenticationRequest, Authenticator, LocalAuthenticator};
use std::sync::atomic::{AtomicBool, Ordering};

static READY: AtomicBool = AtomicBool::new(false);

/// Whether the system has a lock of its own to ask for (something enrolled: a screen lock, a finger, a face), as last
/// learnt.
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// Learns whether the system's lock can be asked for, now and each time the app comes back to the front (the user
/// may have set one up meanwhile).
#[kompozable]
pub fn Watch() {
    let authenticator = LocalAuthenticator.current();
    let scope = remember_coroutine_scope();
    let check = move || {
        let authenticator = authenticator.clone();
        scope.launch(async move {
            let enrolled = authenticator.availability(AllowedAuthenticators::BiometricOrDeviceCredential).await.is_enrolled();
            READY.store(enrolled, Ordering::Relaxed);
        });
    };
    let first = check.clone();
    LaunchedEffect((), async move { first() });
    LifecycleEventEffect(LifecycleEvent::OnResume, on_event = move || check());
}

/// Asks for the system's lock: [`remember_asker`]'s.
#[derive(Clone)]
pub struct Asker {
    authenticator: Authenticator,
    scope: CoroutineScope,
}

impl Asker {
    /// The system's prompt under `title`; `f` is told whether the user proved it was them.
    pub fn ask(&self, title: &str, f: impl FnOnce(bool) + 'static) {
        let (authenticator, title) = (self.authenticator.clone(), title.to_string());
        self.scope.launch(async move {
            // (cancelled, too many tries…: a finger not known only shows in the prompt)
            f(authenticator.authenticate(AuthenticationRequest(title)).await.is_succeeded());
        });
    }
}

#[kompozable]
pub fn remember_asker() -> Asker {
    Asker { authenticator: LocalAuthenticator.current(), scope: remember_coroutine_scope() }
}

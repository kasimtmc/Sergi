//! Which libmpv is loaded: the app's own copy, the system's, in the order the app sets.

use plyg_mpv::library_order;
use std::path::Path;

#[test]
fn the_apps_own_copy_first_unless_the_system_is_asked_for() {
    let own = Path::new("/usr/lib/sergi/libmpv.so.2");
    assert_eq!(library_order(false, Some(own)), ["/usr/lib/sergi/libmpv.so.2", "libmpv.so.2", "libmpv.so"]);
    assert_eq!(library_order(true, Some(own)), ["libmpv.so.2", "libmpv.so", "/usr/lib/sergi/libmpv.so.2"]);
}

#[test]
fn with_no_copy_of_its_own_only_the_systems() {
    assert_eq!(library_order(false, None), ["libmpv.so.2", "libmpv.so"]);
    assert_eq!(library_order(true, None), ["libmpv.so.2", "libmpv.so"]);
}

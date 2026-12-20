//! The library as the UI sees it: the items, read again whenever the platform says they changed.

use crate::platform::Permission;
use sergi_index::MediaItem;
use std::sync::Arc;

#[derive(Clone, PartialEq)]
pub struct Library {
    pub items: Arc<[MediaItem]>,
    pub permission: Permission,
    /// False until the first read is in.
    pub loaded: bool,
    /// Konrul's status (None: not installed, or an older one).
    pub konrul: Option<sergi_index::konrul::KonrulStatus>,
}

impl Default for Library {
    fn default() -> Library {
        Library { items: Arc::from(Vec::new()), permission: Permission::None, loaded: false, konrul: None }
    }
}

//! Which items a grid shows: all, the photos, the moving pictures, an album's, the favorites, the videos, the trash, a memory's days.

use gallery_index::{MediaItem, MediaKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    All,
    /// The photos that stand still.
    Photos,
    /// GIFs, animated WebPs and motion photos (these are among the photos too).
    Moving,
    Album(i64),
    Favorites,
    Videos,
    Trash,
    /// Taken from (ms, inclusive) until (ms, exclusive): a memory's days.
    Between(i64, i64),
    /// A person's photos (`crate::people`'s key).
    Person(i64),
    /// Where they came from (the albums' kinds): the camera's, screenshots, screen recordings, downloads, the rest.
    From(gallery_index::source::Source),
}

impl Filter {
    pub fn keeps(self, item: &MediaItem) -> bool {
        match self {
            Filter::Trash => item.trashed,
            _ if item.trashed => false,
            Filter::All => true,
            Filter::Photos => item.kind == MediaKind::Image && !crate::moving::is_moving(item),
            Filter::Moving => crate::moving::is_moving(item) || crate::moving::is_motion(item),
            Filter::Album(bucket) => item.bucket_id == bucket,
            Filter::Favorites => item.favorite,
            Filter::Videos => item.kind == MediaKind::Video,
            Filter::Between(from, until) => (from..until).contains(&item.sort_time_ms()),
            Filter::Person(key) => crate::people::has(key, item.id),
            Filter::From(source) => gallery_index::source::source_of(&item.path) == source,
        }
    }
}

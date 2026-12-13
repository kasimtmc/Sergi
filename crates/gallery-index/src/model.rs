//! A photo or video as the index knows it (one MediaStore row on Android, one file on the desktop).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaItem {
    /// MediaStore's id on Android; a stable hash of the path on the desktop.
    pub id: i64,
    pub path: String,
    pub mime: String,
    pub kind: MediaKind,
    /// When it was shot (ms since the epoch, UTC); 0 when unknown.
    pub taken_ms: i64,
    pub modified_ms: i64,
    pub width: u32,
    pub height: u32,
    pub size: u64,
    pub duration_ms: u64,
    pub bucket_id: i64,
    pub bucket_name: String,
    pub favorite: bool,
    pub trashed: bool,
    /// When the system empties it from the trash (ms since the epoch); 0 when not in the trash.
    pub expires_ms: i64,
    /// On a disk that isn't there now (Linux: a folder of the library that is missing): listed, not openable.
    pub offline: bool,
}

impl MediaItem {
    /// The time it is sorted and grouped by: when it was shot, else when the file last changed. A shot time days
    /// after the file was written is a camera's wrong clock: the file's time then.
    pub fn sort_time_ms(&self) -> i64 {
        const SLACK_MS: i64 = 2 * 24 * 3_600_000;
        if self.taken_ms > 0 && (self.modified_ms == 0 || self.taken_ms <= self.modified_ms + SLACK_MS) {
            self.taken_ms
        } else {
            self.modified_ms
        }
    }
}

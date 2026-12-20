//! Where a photo or video came from, by its folder: the camera, a screenshot, a screen recording, a download, or
//! anywhere else (the albums' kinds).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Camera,
    Screenshot,
    ScreenRecording,
    Download,
    Other,
}

/// The source of the file at `path`, by the names of the folders it is in (the system's and phone makers' own:
/// DCIM/Camera, Screenshots, ScreenRecorder or "Screen recordings", Download(s)).
pub fn source_of(path: &str) -> Source {
    let folders: Vec<String> = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("").split('/').map(str::to_lowercase).collect();
    let has = |names: &[&str]| folders.iter().any(|f| names.contains(&f.as_str()));
    if has(&["screenshots"]) {
        Source::Screenshot
    } else if has(&["screenrecorder", "screen recordings", "screenrecordings", "screen_recordings", "screen recorder"]) {
        Source::ScreenRecording
    } else if folders.windows(2).any(|w| w[0] == "dcim" && w[1] == "camera") {
        Source::Camera
    } else if has(&["download", "downloads"]) {
        Source::Download
    } else {
        Source::Other
    }
}

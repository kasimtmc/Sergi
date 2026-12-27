//! What Sergi is asked to open from its command line: the desktop's "Open with" (the desktop entry's `%F`), a
//! terminal's `sergi a.jpg`, or a second launch handed to the running Sergi.

use super::OpenRequest;
use std::path::{Path, PathBuf};

/// The request `args` (the files, without the program) make, relative paths taken from `cwd`: none for none; a video
/// first plays it; else its photos, one shown alone or several paged through.
pub fn open_request_of(args: &[String], cwd: &Path) -> Option<OpenRequest> {
    let is_video = |a: &str| sergi_index::probe::kind_of(Path::new(a)).is_some_and(|(_, k)| k == sergi_index::MediaKind::Video);
    let first = args.first()?;
    if is_video(first) {
        let title = Path::new(first).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        return Some(OpenRequest::Video { source: cwd.join(first).to_string_lossy().to_string(), title });
    }
    let mut photos: Vec<PathBuf> = args.iter().filter(|a| !is_video(a)).map(|a| cwd.join(a)).collect();
    match photos.len() {
        0 => None,
        1 => Some(OpenRequest::File { path: photos.remove(0), mime: String::new() }),
        _ => Some(OpenRequest::Files(photos)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn nothing_given_opens_nothing() {
        assert_eq!(open_request_of(&[], Path::new("/home/k")), None);
    }

    #[test]
    fn one_photo_is_shown_alone_from_where_it_was_started() {
        assert_eq!(
            open_request_of(&args(&["a.jpg"]), Path::new("/home/k")),
            Some(OpenRequest::File { path: PathBuf::from("/home/k/a.jpg"), mime: String::new() })
        );
    }

    #[test]
    fn a_video_plays() {
        assert_eq!(
            open_request_of(&args(&["/v/b.MKV", "/p/a.jpg"]), Path::new("/")),
            Some(OpenRequest::Video { source: "/v/b.MKV".into(), title: "b.MKV".into() })
        );
    }

    #[test]
    fn several_photos_are_paged_through_their_videos_left_out() {
        assert_eq!(
            open_request_of(&args(&["a.jpg", "/p/c.mp4", "/p/b.png"]), Path::new("/home/k")),
            Some(OpenRequest::Files(vec![PathBuf::from("/home/k/a.jpg"), PathBuf::from("/p/b.png")]))
        );
    }
}

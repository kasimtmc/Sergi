#!/usr/bin/env python3
"""Builds app/src/ui/icons.rs: the icons Sergi draws, coolicons' bulk-round style (the Yurt design line's shared set),
as KompozR vectors.

Icons: coolicons by Kryston Schwarze (https://github.com/krystonschwarze/coolicons), MIT (app/licenses/coolicons.txt).
Each SVG is 24 by 24, its paths filled with one colour: the body at 40 %, the details whole; the vectors keep that, so
the icon takes the colour it is tinted with. Run with the folder of the set's SVGs (`svg/<name>.svg`):
scripts/build-icons.py <coolicons-bulk-round>/svg
"""
import re
import sys
from pathlib import Path

# Sergi's name for an icon (the Material name it took the place of), coolicons' name, mirrored right to left.
ICONS = [
    ("Add", "plus", False),
    ("AddPhotoAlternate", "image-plus", False),
    ("ArrowBack", "arrow-left", True),
    ("ArrowLeft", "caret-left", True),
    ("ArrowRight", "caret-right", True),
    ("AspectRatio", "aspect-ratio", False),
    ("AutoAwesome", "sparkles", False),
    ("AutoAwesomeMosaic", "layout-bento", False),
    ("AutoFixHigh", "magic-wand", False),
    ("Backspace", "backspace", True),
    ("Bedtime", "moon", False),
    ("Block", "circle-slash", False),
    ("BlurOn", "circle-dotted", False),
    ("Brightness5", "sun-dim", False),
    ("Brightness6", "bulb", False),
    ("BrightnessHigh", "sun-dim", False),
    ("BrokenImage", "image-off", False),
    ("Brush", "brush", False),
    ("CameraAlt", "camera", False),
    ("Check", "check", False),
    ("CheckCircle", "circle-check", False),
    ("Circle", "circle", False),
    ("CleaningServices", "broom", False),
    ("Close", "close", False),
    ("Cloud", "cloud", False),
    ("Colorize", "eyedropper", False),
    ("Compare", "layout-board-split", False),
    ("Compress", "shrink", False),
    ("Computer", "desktop", False),
    ("ContentCopy", "copy", False),
    ("ContentCut", "scissors", False),
    ("Contrast", "contrast", False),
    ("Crop", "crop", False),
    ("DarkMode", "moon", False),
    ("Deblur", "eraser-sparkle", False),
    ("Delete", "trash", False),
    ("DeleteForever", "trash-close", False),
    ("Details", "triangle", False),
    ("Diamond", "gem", False),
    ("DocumentScanner", "scan-text", False),
    ("Download", "download", False),
    ("Draw", "pen-tool", False),
    ("DriveFileMove", "folder-upload", True),
    ("Edit", "pencil", False),
    ("EmojiEmotions", "face-smile", False),
    ("ErrorOutline", "circle-warning", False),
    ("Exposure", "plus-minus", False),
    ("Face", "scan-face", False),
    ("FaceRetouchingNatural", "face-smile-beam", False),
    ("FavoriteBorder", "heart", False),
    ("FileCopy", "copy-plus", False),
    ("FilterDrama", "cloud", False),
    ("FilterNone", "layers", False),
    ("FirstPage", "chevron-left-to-line", False),
    ("FlashOn", "zap", False),
    ("Flip", "flip-horizontal", False),
    ("FlipToBack", "arrow-down-to-line", False),
    ("FlipToFront", "arrow-up-to-line", False),
    ("Folder", "folder", False),
    ("FontDownload", "font", False),
    ("FormatAlignCenter", "text-align-center", False),
    ("FormatAlignLeft", "text-align-left", True),
    ("FormatAlignRight", "text-align-right", True),
    ("FormatBold", "bold", False),
    ("FormatColorFill", "paint-bucket", False),
    ("Forward", "fast-forward", False),
    ("Fullscreen", "fullscreen", False),
    ("FullscreenExit", "fullscreen-exit", False),
    ("GifBox", "gif", False),
    ("Gradient", "shadow", False),
    ("Grain", "more-grid-small", False),
    ("GridOn", "grid", False),
    ("GridView", "grid-alt", False),
    ("Height", "move-vertical", False),
    ("Highlight", "highlighter", False),
    ("Image", "image", False),
    ("Info", "circle-info", False),
    ("Interests", "shapes", False),
    ("InvertColors", "droplet", False),
    ("KeyboardArrowLeft", "chevron-left", True),
    ("KeyboardArrowRight", "chevron-right", True),
    ("Landscape", "mountain", False),
    ("LastPage", "chevron-right-to-line", True),
    ("LibraryMusic", "music-notes", False),
    ("LightMode", "sun", False),
    ("Lock", "lock", False),
    ("LockOpen", "lock-open", False),
    ("Looks", "rainbow", False),
    ("Mood", "face-smile", False),
    ("MoreHoriz", "more-horizontal", False),
    ("MotionPhotosOn", "circle-dashed-play", False),
    ("MusicNote", "music-note", False),
    ("MusicOff", "music-note-off", False),
    ("NightsStay", "moon-star", False),
    ("Opacity", "droplet-percent", False),
    ("OpenInNew", "external-link", True),
    ("Palette", "palette", False),
    ("PanTool", "hand", False),
    ("PanoramaHorizontal", "rectangle-horizontal", False),
    ("PanoramaPhotosphere", "globe", False),
    ("PanoramaVertical", "rectangle-vertical", False),
    ("Pause", "pause", False),
    ("People", "users", False),
    ("PersonRemove", "user-close-corner", False),
    ("PhoneAndroid", "mobile", False),
    ("PhotoAlbum", "images", False),
    ("PictureInPicture", "picture-in-picture", False),
    ("PlayArrow", "play", False),
    ("PlayCircle", "circle-play", False),
    ("PushPin", "pin", False),
    ("Redo", "redo", True),
    ("Refresh", "reload", False),
    ("RemoveRedEye", "eye", False),
    ("Repeat", "repeat", False),
    ("RepeatOne", "repeat-one", False),
    ("Replay", "rewind", False),
    ("Restore", "history", False),
    ("Rotate90DegreesCcw", "rotate-left", False),
    ("Rotate90DegreesCw", "rotate-right", False),
    ("Screenshot", "scan", False),
    ("Search", "search", False),
    ("Send", "paper-plane", True),
    ("Settings", "settings", False),
    ("Share", "share", False),
    ("Shield", "shield", False),
    ("ShowChart", "chart-line", True),
    ("Smartphone", "mobile", False),
    ("Spa", "lotus", False),
    ("Speed", "gauge", False),
    ("Straighten", "spirit-level", False),
    ("Subtitles", "captions", False),
    ("SwapHoriz", "arrow-left-right", False),
    ("TextFields", "text", False),
    ("Texture", "more-grid", False),
    ("Thermostat", "thermometer", False),
    ("TouchApp", "hand-pointer-click", False),
    ("Transform", "vector-square", False),
    ("Tune", "slider-3", False),
    ("Undo", "undo", True),
    ("VerticalAlignBottom", "align-bottom", False),
    ("VerticalAlignCenter", "align-center-vertical", False),
    ("VerticalAlignTop", "align-top", False),
    ("VideoLibrary", "film", False),
    ("Videocam", "video", False),
    ("Vignette", "aperture", False),
    ("VolumeOff", "volume-off", True),
    ("VolumeUp", "volume-high", True),
    ("Wallpaper", "frame", False),
    ("WbSunny", "sun", False),
    ("WbTwilight", "sunset", False),
    ("ZoomOutMap", "expand", False),
]
# Drawn whole, its body as dark as its details: a state shown on (a favourite's heart beside FavoriteBorder's).
SOLID = [("Favorite", "heart", False)]

PATH = re.compile(r'<path(?P<attrs>[^>]*?)\sd="(?P<d>[^"]+)"[^>]*/>')


def paths(svg: Path, solid: bool) -> list[tuple[float, str]]:
    text = svg.read_text()
    if re.search(r"<(circle|rect|ellipse|line|polyline|polygon)\b|stroke=|transform=|fill-rule", text):
        sys.exit(f"{svg}: more than plain filled paths")
    found = []
    for m in PATH.finditer(text):
        alpha = 1.0
        o = re.search(r'fill-opacity="([^"]+)"', m.group("attrs"))
        if o and not solid:
            alpha = float(o.group(1))
        found.append((alpha, m.group("d")))
    if not found:
        sys.exit(f"{svg}: no path")
    return found


def main() -> None:
    folder = Path(sys.argv[1])
    out = Path(__file__).resolve().parent.parent / "app/src/ui/icons.rs"
    lines = []
    for (name, source, mirror), solid in [(i, False) for i in ICONS] + [(i, True) for i in SOLID]:
        body = ", ".join(f'({a!r}, "{d}")' for a, d in paths(folder / f"{source}.svg", solid))
        how = "drawn whole" if solid else "its body at 40 %"
        mirrored = ", mirrored right to left" if mirror else ""
        lines.append(f"    /// coolicons' `{source}`, {how}{mirrored}.\n    {name} {str(mirror).lower()} [{body}]")
    names = [n for n, _, _ in ICONS + SOLID]
    if len(names) != len(set(names)):
        sys.exit("an icon named twice")
    out.write_text(HEAD + ",\n".join(lines) + ",\n}\n" + TAIL)
    print(f"{out}: {len(names)} icons")


HEAD = '''//! The icons Sergi draws: coolicons' bulk-round style (the Yurt design line's shared set; MIT, Kryston Schwarze,
//! app/licenses/coolicons.txt), each named for the Material icon it took the place of. A path fills at its alpha (the
//! body 40 %, the details whole) and the icon takes the colour it is tinted with (`Icon`'s tint, the content colour).
//! Made by scripts/build-icons.py: change the list there, not this file.

#![allow(non_snake_case)]

use kompoz::graphics::{add_path_nodes, Color, Dp, ImageVector, SolidColor, VectorPath};
use std::sync::OnceLock;

/// An icon of its paths, each its alpha and its SVG path data, 24 by 24.
fn build(name: &str, mirror: bool, paths: &[(f32, &str)]) -> ImageVector {
    let mut builder = ImageVector::Builder(
        name,
        Dp(24.0),
        Dp(24.0),
        24.0,
        24.0,
        Color::Unspecified,
        kompoz::graphics::DefaultTintBlendMode,
        mirror,
    );
    for (alpha, data) in paths {
        builder.add_path_of(VectorPath {
            path_data: add_path_nodes(data),
            fill: Some(SolidColor(Color::Black)),
            fill_alpha: *alpha,
            ..VectorPath::default()
        });
    }
    builder.build()
}

macro_rules! icons {
    ($( $(#[$attr:meta])* $name:ident $mirror:literal [$( ($alpha:literal, $data:literal) ),*] ),* $(,)?) => {
        $(
            $(#[$attr])*
            pub fn $name() -> ImageVector {
                static ICON: OnceLock<ImageVector> = OnceLock::new();
                ICON.get_or_init(|| build(stringify!($name), $mirror, &[$(($alpha, $data)),*])).clone()
            }
        )*
        /// Every icon, by name (for the tests).
        #[cfg(test)]
        pub(crate) fn all() -> Vec<(&'static str, fn() -> ImageVector)> {
            vec![$((stringify!($name), $name as fn() -> ImageVector)),*]
        }
    };
}

icons! {
'''

TAIL = '''
#[cfg(test)]
mod tests {
    use super::*;
    use kompoz::graphics::VectorNode;

    fn alphas(icon: &ImageVector) -> Vec<f32> {
        icon.root().children.iter().filter_map(|n| match n { VectorNode::Path(p) => Some(p.fill_alpha), _ => None }).collect()
    }

    #[test]
    fn every_icon_is_24_by_24_and_drawn_at_the_sets_two_alphas() {
        for (name, icon) in all() {
            let icon = icon();
            assert_eq!((icon.viewport_width(), icon.viewport_height()), (24.0, 24.0), "{name}");
            let a = alphas(&icon);
            assert!(!a.is_empty(), "{name} has paths");
            assert!(a.iter().all(|a| *a == 1.0 || (*a - 0.4).abs() < 1e-6), "{name}: {a:?}");
        }
    }

    #[test]
    fn a_favourite_is_drawn_whole_and_the_heart_to_choose_it_is_not() {
        assert!(alphas(&Favorite()).iter().all(|a| *a == 1.0));
        assert!(alphas(&FavoriteBorder()).iter().any(|a| *a < 1.0));
    }

    #[test]
    fn what_points_a_way_is_mirrored_right_to_left() {
        assert!(ArrowBack().auto_mirror() && Undo().auto_mirror() && Send().auto_mirror());
        assert!(!Delete().auto_mirror() && !PlayArrow().auto_mirror());
    }
}
'''

if __name__ == "__main__":
    main()

//! The app's settings: the look, the grid and what it leaves out, how edits are saved, the player, the device Konrul
//! sends to; kept in the app's own files (`settings.txt`, one `name=value` a line), a state the UI follows.

use crate::platform::bridge;
pub use sergi_index::trash::TrashMode;
use kompoz::prelude::*;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    /// The system's light or dark.
    Auto,
    Light,
    Dark,
}

/// The UI's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// The system's (what the platform tells the app).
    System,
    Turkish,
    English,
}

impl Language {
    /// KompozR's texts in the chosen language (Sergi's own resources follow their locale), or none: the system's,
    /// as the platform gave them.
    pub fn strings(self) -> Option<kompoz::ui::strings::Strings> {
        match self {
            Language::System => None,
            Language::Turkish => Some(kompoz::ui::strings::Strings::for_language("tr")),
            Language::English => Some(kompoz::ui::strings::Strings::for_language("en")),
        }
    }
}

/// What the editor's "Save" does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAs {
    /// Asks each time.
    Ask,
    Copy,
    /// Over the original (the system still asks).
    Over,
}

/// What opens the hidden albums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockWith {
    /// The user's own PIN (`vault.rs`).
    Own,
    /// The phone's lock: fingerprint, face, PIN, pattern.
    Phone,
}

/// The JPEG qualities offered.
pub const QUALITIES: [u8; 3] = [85, 92, 100];
/// The seconds a double tap (and the player's buttons) can jump.
pub const SEEK_STEPS: [u32; 3] = [5, 10, 30];
/// The subtitles' sizes, in percent.
pub const SUBTITLE_SIZES: [u32; 3] = [75, 100, 140];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    /// The system's colours (made from the wallpaper), else the app's own.
    pub system_colors: bool,
    /// The app's picture among the recent apps blurred.
    pub blur_recents: bool,
    /// The home screen and the albums stand on their newest picture's colours, else on our own warm glow.
    pub photo_ground: bool,
    /// Sergi's updates asked for by themselves (20 s after the start, then every 12 hours).
    pub update_check: bool,
    /// The grids' columns as the app opens (a pinch changes them until it closes).
    pub columns: u32,
    /// Memories on the albums' screen.
    pub memories: bool,
    /// The albums (their folders' ids) shown in the hidden albums' area only.
    pub hidden: Vec<i64>,
    /// Single photos and videos (their ids) in the locked album, in the hidden albums' area.
    pub locked: Vec<i64>,
    /// The hidden albums' area is locked.
    pub lock: bool,
    pub lock_with: LockWith,
    /// JPEG quality of a saved edit or collage.
    pub quality: u8,
    pub save_as: SaveAs,
    /// Every video on mpv, not only what KompozR's engine can't play.
    pub always_mpv: bool,
    /// How far a double tap and the player's buttons jump, in seconds.
    pub seek_step: u32,
    /// Vertical drags on the player change the brightness and the volume.
    pub swipes: bool,
    /// A video's subtitles shown as it opens.
    pub subtitles: bool,
    /// The subtitles' size in percent.
    pub subtitle_size: u32,
    /// The device "Send to device" goes to (Konrul's id), or none: the one online, a choice if several.
    pub device: Option<String>,
    /// Linux: the library's folders (none: Pictures and Videos).
    pub folders: Vec<std::path::PathBuf>,
    /// Linux: where trashed files go.
    pub trash_mode: TrashMode,
    /// Linux: the system's libmpv before Sergi's own (which has no HEVC or VVC decoder), from the next start.
    pub system_mpv: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: Theme::Auto,
            language: Language::System,
            system_colors: true,
            blur_recents: true,
            photo_ground: true,
            update_check: true,
            columns: 4,
            memories: true,
            hidden: Vec::new(),
            locked: Vec::new(),
            lock: true,
            lock_with: LockWith::Own,
            quality: sergi_edit::QUALITY,
            save_as: SaveAs::Ask,
            always_mpv: false,
            seek_step: 10,
            swipes: true,
            subtitles: true,
            subtitle_size: 100,
            device: None,
            folders: Vec::new(),
            trash_mode: TrashMode::PerDisk,
            system_mpv: false,
        }
    }
}

/// `v` as a number if it is one of `of`, else `or`.
fn one_of<T: std::str::FromStr + PartialEq + Copy>(v: &str, of: &[T], or: T) -> T {
    v.parse().ok().filter(|x| of.contains(x)).unwrap_or(or)
}

impl Settings {
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((name, v)) = line.trim().split_once('=') else { continue };
            match name {
                "theme" => {
                    s.theme = match v {
                        "light" => Theme::Light,
                        "dark" => Theme::Dark,
                        _ => Theme::Auto,
                    }
                }
                "language" => {
                    s.language = match v {
                        "tr" => Language::Turkish,
                        "en" => Language::English,
                        _ => Language::System,
                    }
                }
                "system_colors" => s.system_colors = v != "0",
                "blur_recents" => s.blur_recents = v != "0",
                "photo_ground" => s.photo_ground = v != "0",
                "update_check" => s.update_check = v != "0",
                "columns" => s.columns = one_of(v, &sergi_index::COLUMN_STEPS, s.columns),
                "memories" => s.memories = v != "0",
                "hidden" => s.hidden = v.split(',').filter_map(|b| b.parse().ok()).collect(),
                "locked" => s.locked = v.split(',').filter_map(|b| b.parse().ok()).collect(),
                "lock" => s.lock = v != "0",
                "lock_with" => s.lock_with = if v == "phone" { LockWith::Phone } else { LockWith::Own },
                "quality" => s.quality = one_of(v, &QUALITIES, s.quality),
                "save_as" => {
                    s.save_as = match v {
                        "copy" => SaveAs::Copy,
                        "over" => SaveAs::Over,
                        _ => SaveAs::Ask,
                    }
                }
                "always_mpv" => s.always_mpv = v == "1",
                "seek_step" => s.seek_step = one_of(v, &SEEK_STEPS, s.seek_step),
                "swipes" => s.swipes = v != "0",
                "subtitles" => s.subtitles = v != "0",
                "subtitle_size" => s.subtitle_size = one_of(v, &SUBTITLE_SIZES, s.subtitle_size),
                "computer" => s.device = (!v.is_empty()).then(|| v.to_string()),
                "folder" if !v.is_empty() => s.folders.push(v.into()),
                "trash" => s.trash_mode = if v == "home" { TrashMode::OneOnHome } else { TrashMode::PerDisk },
                "system_mpv" => s.system_mpv = v == "1",
                _ => {}
            }
        }
        s
    }

    fn text(&self) -> String {
        let theme = match self.theme {
            Theme::Auto => "auto",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let save_as = match self.save_as {
            SaveAs::Ask => "ask",
            SaveAs::Copy => "copy",
            SaveAs::Over => "over",
        };
        let hidden: Vec<String> = self.hidden.iter().map(i64::to_string).collect();
        let locked: Vec<String> = self.locked.iter().map(i64::to_string).collect();
        [
            ("theme", theme.to_string()),
            ("language", match self.language {
                Language::System => "system",
                Language::Turkish => "tr",
                Language::English => "en",
            }.to_string()),
            ("system_colors", (self.system_colors as u8).to_string()),
            ("blur_recents", (self.blur_recents as u8).to_string()),
            ("photo_ground", (self.photo_ground as u8).to_string()),
            ("update_check", (self.update_check as u8).to_string()),
            ("columns", self.columns.to_string()),
            ("memories", (self.memories as u8).to_string()),
            ("hidden", hidden.join(",")),
            ("locked", locked.join(",")),
            ("lock", (self.lock as u8).to_string()),
            ("lock_with", if self.lock_with == LockWith::Phone { "phone" } else { "own" }.to_string()),
            ("quality", self.quality.to_string()),
            ("save_as", save_as.to_string()),
            ("always_mpv", (self.always_mpv as u8).to_string()),
            ("system_mpv", (self.system_mpv as u8).to_string()),
            ("seek_step", self.seek_step.to_string()),
            ("swipes", (self.swipes as u8).to_string()),
            ("subtitles", (self.subtitles as u8).to_string()),
            ("subtitle_size", self.subtitle_size.to_string()),
            ("computer", self.device.clone().unwrap_or_default()),
            ("trash", if self.trash_mode == TrashMode::OneOnHome { "home" } else { "disk" }.to_string()),
        ]
        .iter()
        .map(|(name, v)| format!("{name}={v}\n"))
        .chain(self.folders.iter().map(|f| format!("folder={}\n", f.display())))
        .collect()
    }
}

impl Settings {
    /// The settings as this platform can have them: what it lacks read as what it has (a file from a phone on Linux:
    /// KompozR's player, Sergi's own PIN).
    pub fn for_platform(mut self, has: impl Fn(crate::platform::Feature) -> bool) -> Settings {
        use crate::platform::Feature;
        if !has(Feature::MpvPicture) {
            self.always_mpv = false;
        }
        if !has(Feature::PhoneLock) {
            self.lock_with = LockWith::Own;
        }
        if !has(Feature::RecentsBlur) {
            self.blur_recents = false;
        }
        self
    }
}

fn state() -> &'static MutableState<Settings> {
    static STATE: OnceLock<MutableState<Settings>> = OnceLock::new();
    STATE.get_or_init(|| {
        let text = std::fs::read_to_string(bridge().data_dir().join("settings.txt")).unwrap_or_default();
        mutable_state_of(Settings::parse(&text).for_platform(|f| bridge().has(f)))
    })
}

/// The settings (a state: the UI follows it).
pub fn get() -> Settings {
    state().get()
}

/// The system's colours, dark or light (what Konrul shows): the desktop's own first (Android's, made from the
/// wallpaper; KDE's accent, which Plasma makes from the wallpaper too), else the wallpaper's as KompozR reads it,
/// else Material's.
pub fn system_scheme(dark: bool) -> ColorScheme {
    match (is_dynamic_color_available(), is_wallpaper_color_available(), dark) {
        (true, _, true) => dynamic_dark_color_scheme(),
        (true, _, false) => dynamic_light_color_scheme(),
        (false, true, true) => wallpaper_dark_color_scheme(),
        (false, true, false) => wallpaper_light_color_scheme(),
        (false, false, true) => dark_color_scheme(),
        (false, false, false) => light_color_scheme(),
    }
}

/// The dark scheme of the screens that are always dark (the player, the editors, the collage): the system's colours'
/// dark one when they are on, else Material's.
pub fn dark_scheme() -> ColorScheme {
    if get().system_colors { system_scheme(true) } else { dark_color_scheme() }
}

/// Changes the settings, kept at once.
pub fn change(f: impl FnOnce(&mut Settings)) {
    let mut s = get();
    f(&mut s);
    let dir = bridge().data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("settings.txt"), s.text());
    state().set(s);
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn android_only_settings_read_as_linux_ones() {
        use crate::platform::Feature;
        let s = Settings { always_mpv: true, lock_with: LockWith::Phone, blur_recents: true, ..Settings::default() };
        let linux = s.clone().for_platform(|_| false);
        assert!(!linux.always_mpv);
        // (a desktop window would blur whenever it loses focus, with no setting left to stop it)
        assert!(!linux.blur_recents);
        assert_eq!(linux.lock_with, LockWith::Own);
        let android = s.clone().for_platform(|_| true);
        assert_eq!(android, s);
        // (each by its own feature)
        let picture_only = s.for_platform(|f| f == Feature::MpvPicture);
        assert!(picture_only.always_mpv);
        assert_eq!(picture_only.lock_with, LockWith::Own);
    }

    #[test]
    fn kept_and_read_back() {
        let s = Settings {
            blur_recents: false,
            photo_ground: false,
            update_check: false,
            theme: Theme::Dark,
            language: Language::English,
            system_colors: false,
            columns: 6,
            memories: false,
            hidden: vec![-12, 34],
            locked: vec![5, -6],
            lock: false,
            lock_with: LockWith::Phone,
            quality: 100,
            save_as: SaveAs::Over,
            always_mpv: true,
            seek_step: 30,
            swipes: false,
            subtitles: false,
            subtitle_size: 140,
            device: Some("dev-a".into()),
            folders: vec!["/x".into()],
            trash_mode: TrashMode::OneOnHome,
            system_mpv: true,
        };
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
        assert_eq!(Settings::parse(""), Settings::default());
    }

    #[test]
    fn the_language_is_the_systems_unless_one_is_chosen() {
        assert_eq!(Settings::default().language, Language::System);
        for language in [Language::System, Language::Turkish, Language::English] {
            let s = Settings { language, ..Settings::default() };
            assert_eq!(Settings::parse(&s.text()), s);
        }
        assert_eq!(Settings::parse("language=xx\n").language, Language::System);
        // (the system's: what the platform gave stays; a choice: KompozR's texts in that language)
        assert_eq!(Language::System.strings(), None);
        assert_eq!(Language::Turkish.strings().map(|s| s.locale), Some("tr".to_string()));
        assert_eq!(Language::English.strings().map(|s| s.locale), Some("en".to_string()));
    }

    #[test]
    fn sergis_own_libmpv_unless_asked() {
        assert!(!Settings::default().system_mpv);
        assert!(Settings::parse("system_mpv=1\n").system_mpv);
    }

    #[test]
    fn folders_and_trash_round_trip() {
        let s = Settings::parse("folder=/a\nfolder=/b c\ntrash=home\n");
        assert_eq!(s.folders, vec![std::path::PathBuf::from("/a"), std::path::PathBuf::from("/b c")]);
        assert_eq!(s.trash_mode, TrashMode::OneOnHome);
        assert_eq!(Settings::parse(&s.text()), s);
        assert_eq!(Settings::default().trash_mode, TrashMode::PerDisk);
        assert!(Settings::default().folders.is_empty());
    }

    #[test]
    fn older_files_and_bad_values_fall_back() {
        assert_eq!(Settings::parse("theme=light\nunknown=1"), Settings { theme: Theme::Light, ..Settings::default() });
        assert_eq!(Settings::parse("columns=0\nquality=300\nseek_step=x\nsubtitle_size=1\nhidden=\ncomputer="), Settings::default());
    }
}

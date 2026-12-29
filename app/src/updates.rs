//! Sergi's own updates, as Konrul has them: the latest GitHub release asked for (by the Check button, and by itself
//! 20 s after the start and every 12 hours when the setting is on), the file for this install downloaded, checked
//! against the release's SHA256SUMS and installed by the way this copy was installed: Android's package installer,
//! the AppImage put in place of itself, pacman, apt or rpm through pkexec, a Flatpak opened in the software centre;
//! a copy from a .tar.gz or a build of its own opens the release's page. Sergi starts again after installing (not on
//! Android and Flatpak: the system does it there).

use crate::json_fields::{flag, string, unsigned};
use crate::platform::bridge;
use kompoz::prelude::*;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// The releases, newest first (a list, empty while there is none: `releases/latest` answers 404 then, which a
/// download can't tell from no network).
const RELEASES: &str = "https://api.github.com/repos/kasimtmc/Sergi/releases?per_page=20";
/// The first check after the start, then one every 12 hours.
const FIRST_CHECK: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);

/// A release as the update needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Its version, without the tag's `v`.
    pub version: String,
    /// Its page (its notes).
    pub page: String,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// How this copy of Sergi was installed: what its update is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The phone: the APK through Android's package installer.
    Android,
    /// An AppImage at this path: the new one put in its place.
    AppImage(PathBuf),
    /// Arch's package (sergi-bin): `pacman -U`.
    Pacman,
    /// The .deb: apt (dpkg where there is no apt).
    Deb,
    /// The .rpm: `rpm -U`.
    Rpm,
    /// The Flatpak: the new bundle opened in the software centre.
    Flatpak,
    /// A .tar.gz or a build of its own: the release's page opened.
    Other,
}

impl Kind {
    /// The end of the release file's name for this install (none: the page is opened).
    pub fn suffix(&self) -> Option<&'static str> {
        Some(match self {
            Kind::Android => "-android-arm64.apk",
            Kind::AppImage(_) => "-linux-x86_64.AppImage",
            Kind::Pacman => "-x86_64.pkg.tar.zst",
            Kind::Deb => "-linux-x86_64.deb",
            Kind::Rpm => "-linux-x86_64.rpm",
            Kind::Flatpak => "-linux-x86_64.flatpak",
            Kind::Other => return None,
        })
    }

    /// Whether Sergi starts again after installing (Android and the software centre do it themselves).
    pub fn restarts(&self) -> bool {
        matches!(self, Kind::AppImage(_) | Kind::Pacman | Kind::Deb | Kind::Rpm)
    }
}

/// What the computer says of itself, for [`kind_of`] (the tests give their own).
pub struct Probe<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// Whether a path exists (a glob's start for pacman's folder).
    pub pacman_has: &'a dyn Fn() -> bool,
    pub deb_has: &'a dyn Fn() -> bool,
    pub rpm_has: &'a dyn Fn() -> bool,
    pub exe: PathBuf,
}

/// How this copy was installed, on a computer.
pub fn kind_of(p: &Probe) -> Kind {
    if (p.env)("FLATPAK_ID").is_some_and(|v| !v.is_empty()) {
        return Kind::Flatpak;
    }
    if let Some(image) = (p.env)("APPIMAGE").filter(|v| !v.is_empty()) {
        return Kind::AppImage(PathBuf::from(image));
    }
    // (the packages put the program under /usr; a copy elsewhere is the .tar.gz's or a build)
    if p.exe.starts_with("/usr") {
        if (p.pacman_has)() {
            return Kind::Pacman;
        }
        if (p.deb_has)() {
            return Kind::Deb;
        }
        if (p.rpm_has)() {
            return Kind::Rpm;
        }
    }
    Kind::Other
}

/// This copy's kind.
pub fn kind() -> Kind {
    if cfg!(target_os = "android") {
        return Kind::Android;
    }
    let env = |k: &str| std::env::var(k).ok();
    let pacman = || {
        std::fs::read_dir("/var/lib/pacman/local")
            .map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("sergi-bin-")))
            .unwrap_or(false)
    };
    let deb = || Path::new("/var/lib/dpkg/info/sergi.list").exists();
    let rpm = || {
        std::process::Command::new("rpm")
            .args(["-q", "--quiet", "sergi"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let exe = std::env::current_exe().unwrap_or_default();
    kind_of(&Probe { env: &env, pacman_has: &pacman, deb_has: &deb, rpm_has: &rpm, exe })
}

/// Whether `latest` is newer than `now`: their numbers compared one by one (what follows a `-` or `+` left out, so
/// a pre-release is never newer than its version).
pub fn newer(latest: &str, now: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        let v = v.trim().trim_start_matches('v');
        let v = v.split(['-', '+']).next().unwrap_or("");
        v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    }
    let (a, b) = (parts(latest), parts(now));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The release in GitHub's answer (none: not one, or a draft or pre-release).
pub fn parse_release(text: &str) -> Option<Release> {
    let v = Json.try_parse_to_json_element(text).ok()?;
    if flag(v.get("draft")) == Some(true) || flag(v.get("prerelease")) == Some(true) {
        return None;
    }
    let version = string(v.get("tag_name"))?.trim_start_matches('v').to_string();
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Asset {
                        name: string(x.get("name"))?.to_string(),
                        url: string(x.get("browser_download_url"))?.to_string(),
                        size: unsigned(x.get("size")).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Release { version, page: string(v.get("html_url")).unwrap_or("").to_string(), assets })
}

/// The newest release in GitHub's list, drafts and pre-releases left out (Some(None): there is none; None: the
/// answer isn't a list, a rate limit's message say).
pub fn latest_of(text: &str) -> Option<Option<Release>> {
    let v = Json.try_parse_to_json_element(text).ok()?;
    let list = v.as_array()?;
    let mut newest: Option<Release> = None;
    for r in list.iter().filter_map(|r| parse_release(&r.to_string())) {
        if newest.as_ref().is_none_or(|n| newer(&r.version, &n.version)) {
            newest = Some(r);
        }
    }
    Some(newest)
}

/// The release's file for this install (none: it has none).
pub fn asset_for<'a>(release: &'a Release, kind: &Kind) -> Option<&'a Asset> {
    let suffix = kind.suffix()?;
    // (an unsigned APK, a CI build without the key, couldn't update the installed one)
    release.assets.iter().find(|a| a.name.ends_with(suffix) && !a.name.ends_with("-unsigned.apk"))
}

/// `name`'s SHA-256 in a SHA256SUMS file (`<hash>  <name>`, `*<name>` for a binary one).
pub fn sum_of(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| hash.to_lowercase())
    })
}

/// What went wrong, for the card.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// GitHub or the file couldn't be reached.
    Network,
    /// The file came, but its SHA-256 isn't the release's.
    Corrupt,
    /// pkexec isn't here: the package is to be installed by hand.
    NoPkexec,
    /// The password was not given.
    Denied,
    /// The package manager stopped with this code.
    Install(i32),
    /// Android: Sergi may not install apps yet (its settings page was opened).
    Permission,
    /// Something else, as told.
    Other(String),
}

/// The update's state, as the card shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { done: u64, total: u64 },
    Installing,
    Failed(Failure),
    /// Android: Sergi may not install apps yet; its settings page was opened, and Update is to be tapped again.
    NeedsPermission(Release),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Status::Checking | Status::Downloading { .. } | Status::Installing)
    }

    /// The release Update goes to (one is out, or Android's permission is awaited for it).
    pub fn release(&self) -> Option<&Release> {
        match self {
            Status::Available(r) | Status::NeedsPermission(r) => Some(r),
            _ => None,
        }
    }
}

fn state() -> &'static MutableState<Status> {
    static STATE: OnceLock<MutableState<Status>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(Status::Idle))
}

/// The update's state now (a state: the card follows it).
pub fn status() -> Status {
    state().get()
}

fn set(s: Status) {
    state().set(s);
}

/// This copy's version (`SERGI_UPDATE_FROM` in its place, to try an update).
pub fn version() -> String {
    std::env::var("SERGI_UPDATE_FROM").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

fn dir() -> PathBuf {
    bridge().cache_dir().join("updates")
}

/// The latest release (None: there is none yet), on the caller's thread.
fn latest() -> Result<Option<Release>, Failure> {
    let _ = std::fs::create_dir_all(dir());
    let file = dir().join("releases.json");
    let _ = std::fs::remove_file(&file);
    if !bridge().download(RELEASES, &file) {
        return Err(Failure::Network);
    }
    let text = std::fs::read_to_string(&file).map_err(|_| Failure::Network)?;
    let _ = std::fs::remove_file(&file);
    latest_of(&text).ok_or(Failure::Network)
}

/// Asks GitHub for the latest release, on a worker; `quiet` (the check by itself): a failure leaves the card as it
/// was.
pub fn check(quiet: bool) {
    if status().busy() {
        return;
    }
    let before = status();
    set(Status::Checking);
    std::thread::Builder::new()
        .name("sergi-update-check".into())
        .spawn(move || {
            let now = version();
            set(match latest() {
                Ok(Some(r)) if newer(&r.version, &now) => Status::Available(r),
                Ok(_) => Status::UpToDate,
                Err(_) if quiet => match before {
                    Status::Failed(_) => Status::Idle,
                    b => b,
                },
                Err(e) => Status::Failed(e),
            });
        })
        .expect("update check worker");
}

/// The checks by themselves: the first 20 s after the start, then every 12 hours, while the setting is on.
pub fn start_checks() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::Builder::new()
            .name("sergi-update-ticks".into())
            .spawn(|| {
                // (what an earlier update left)
                let _ = std::fs::remove_dir_all(dir());
                std::thread::sleep(FIRST_CHECK);
                loop {
                    if crate::settings::get().update_check && matches!(status(), Status::Idle | Status::UpToDate) {
                        check(true);
                    }
                    std::thread::sleep(CHECK_EVERY);
                }
            })
            .expect("update ticks worker");
    });
}

/// Updates to `release`: its file for this install downloaded, checked and installed, on a worker. A kind with no
/// file opens the release's page.
pub fn update(release: Release) {
    if status().busy() {
        return;
    }
    let kind = kind();
    let Some(asset) = asset_for(&release, &kind).cloned() else {
        open(&release.page);
        return;
    };
    set(Status::Downloading { done: 0, total: asset.size });
    std::thread::Builder::new()
        .name("sergi-update".into())
        .spawn(move || {
            let result = fetch(&release, &asset).and_then(|file| {
                set(Status::Installing);
                install(&kind, &file)
            });
            match result {
                Ok(()) if kind.restarts() => restart(&kind),
                Ok(()) => set(Status::Available(release)),
                Err(Failure::Permission) => set(Status::NeedsPermission(release)),
                Err(e) => set(Status::Failed(e)),
            }
        })
        .expect("update worker");
}

/// The asset downloaded into the updates' folder and checked against SHA256SUMS: its path.
fn fetch(release: &Release, asset: &Asset) -> Result<PathBuf, Failure> {
    let _ = std::fs::create_dir_all(dir());
    let file = dir().join(&asset.name);
    let part = dir().join(format!("{}.part", asset.name));
    let _ = std::fs::remove_file(&file);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = {
        let (part, stop, total) = (part.clone(), stop.clone(), asset.size);
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let done = std::fs::metadata(&part).map_or(0, |m| m.len());
                set(Status::Downloading { done, total });
                std::thread::sleep(Duration::from_millis(400));
            }
        })
    };
    let ok = bridge().download(&asset.url, &part);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = watch.join();
    if !ok {
        return Err(Failure::Network);
    }
    let sums = release.assets.iter().find(|a| a.name == "SHA256SUMS").ok_or(Failure::Corrupt)?;
    let sums_file = dir().join("SHA256SUMS");
    let _ = std::fs::remove_file(&sums_file);
    if !bridge().download(&sums.url, &sums_file) {
        return Err(Failure::Network);
    }
    let want = std::fs::read_to_string(&sums_file).ok().and_then(|t| sum_of(&t, &asset.name));
    if want.is_none() || sha256(&part).ok() != want {
        let _ = std::fs::remove_file(&part);
        return Err(Failure::Corrupt);
    }
    std::fs::rename(&part, &file).map_err(|e| Failure::Other(e.to_string()))?;
    Ok(file)
}

fn sha256(file: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(file)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Installs the downloaded file the way this copy was installed.
fn install(kind: &Kind, file: &Path) -> Result<(), Failure> {
    match kind {
        Kind::Android => bridge().install_update(file),
        Kind::AppImage(image) => {
            let new = image.with_extension("AppImage.new");
            std::fs::copy(file, &new).map_err(|e| Failure::Other(e.to_string()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(|e| Failure::Other(e.to_string()))?;
            }
            std::fs::rename(&new, image).map_err(|e| Failure::Other(e.to_string()))
        }
        Kind::Pacman => as_root(&["pacman", "-U", "--noconfirm"], file),
        Kind::Deb if has("apt-get") => as_root(&["apt-get", "install", "-y", "--allow-downgrades"], file),
        Kind::Deb => as_root(&["dpkg", "-i"], file),
        Kind::Rpm => as_root(&["rpm", "-U", "--oldpackage"], file),
        Kind::Flatpak => {
            open(&file.to_string_lossy());
            Ok(())
        }
        Kind::Other => Ok(()),
    }
}

/// Whether `program` is on the PATH.
fn has(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

/// `command` and the file run as root through pkexec (its own password prompt).
fn as_root(command: &[&str], file: &Path) -> Result<(), Failure> {
    if !has("pkexec") {
        return Err(Failure::NoPkexec);
    }
    let status = std::process::Command::new("pkexec")
        .args(command)
        .arg(file)
        .status()
        .map_err(|e| Failure::Other(e.to_string()))?;
    match status.code() {
        Some(0) => Ok(()),
        // (pkexec: the password not given, or not allowed)
        Some(126 | 127) => Err(Failure::Denied),
        Some(c) => Err(Failure::Install(c)),
        None => Err(Failure::Install(-1)),
    }
}

/// Opens an address or a file in the system's own app for it.
fn open(target: &str) {
    if target.is_empty() {
        return;
    }
    bridge().open_link(target);
}

/// Sergi started again once this process has ended, then this one ended.
fn restart(kind: &Kind) {
    let program = match kind {
        Kind::AppImage(image) => image.clone(),
        _ => PathBuf::from("/usr/bin/sergi"),
    };
    let wait = format!("while kill -0 {} 2>/dev/null; do sleep 0.2; done; exec \"$0\"", std::process::id());
    let started = std::process::Command::new("setsid").args(["sh", "-c", &wait]).arg(&program).spawn().is_ok();
    if started {
        std::process::exit(0);
    }
    set(Status::Failed(Failure::Other(format!("{} could not be started again", program.display()))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_newer_by_its_numbers_one_by_one() {
        assert!(newer("0.2.0", "0.1.0"));
        assert!(newer("v0.1.1", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(!newer("0.1", "0.1.0"));
    }

    #[test]
    fn a_pre_release_is_not_newer_than_its_version() {
        assert!(!newer("0.2.0-beta.1", "0.2.0"));
        assert!(newer("0.2.0-beta.1", "0.1.0"));
        assert!(!newer("0.1.0+build", "0.1.0"));
    }

    const ANSWER: &str = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/kasimtmc/Sergi/releases/tag/v0.2.0",
        "draft":false,"prerelease":false,"body":"notes","assets":[
        {"name":"sergi-0.2.0-android-arm64.apk","browser_download_url":"https://x/apk","size":90},
        {"name":"sergi-0.2.0-linux-x86_64.AppImage","browser_download_url":"https://x/appimage","size":80},
        {"name":"sergi-0.2.0-linux-x86_64.deb","browser_download_url":"https://x/deb","size":70},
        {"name":"sergi-0.2.0-linux-x86_64.rpm","browser_download_url":"https://x/rpm","size":60},
        {"name":"sergi-0.2.0-linux-x86_64.flatpak","browser_download_url":"https://x/flatpak","size":50},
        {"name":"sergi-0.2.0-linux-x86_64.tar.gz","browser_download_url":"https://x/tar","size":40},
        {"name":"sergi-bin-0.2.0-1-x86_64.pkg.tar.zst","browser_download_url":"https://x/pacman","size":30},
        {"name":"SHA256SUMS","browser_download_url":"https://x/sums","size":20}]}"#;

    #[test]
    fn githubs_answer_gives_the_version_its_page_and_its_files() {
        let r = parse_release(ANSWER).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.page, "https://github.com/kasimtmc/Sergi/releases/tag/v0.2.0");
        assert_eq!(r.assets.len(), 8);
        assert_eq!(r.assets[0], Asset { name: "sergi-0.2.0-android-arm64.apk".into(), url: "https://x/apk".into(), size: 90 });
    }

    #[test]
    fn a_draft_a_pre_release_or_another_answer_is_no_release() {
        assert_eq!(parse_release(&ANSWER.replace("\"prerelease\":false", "\"prerelease\":true")), None);
        assert_eq!(parse_release(&ANSWER.replace("\"draft\":false", "\"draft\":true")), None);
        assert_eq!(parse_release(r#"{"message":"Not Found"}"#), None);
        assert_eq!(parse_release("not json"), None);
    }

    #[test]
    fn the_list_gives_its_newest_release_leaving_drafts_and_pre_releases_out() {
        let pre = ANSWER.replace("v0.2.0", "v0.3.0-beta.1").replace("\"prerelease\":false", "\"prerelease\":true");
        let list = format!("[{pre},{ANSWER},{}]", ANSWER.replace("v0.2.0", "v0.1.0"));
        assert_eq!(latest_of(&list).map(|r| r.map(|r| r.version)), Some(Some("0.2.0".to_string())));
        assert_eq!(latest_of("[]"), Some(None));
        assert_eq!(latest_of(r#"{"message":"API rate limit exceeded"}"#), None);
        assert_eq!(latest_of("<html>"), None);
    }

    #[test]
    fn each_install_takes_its_own_file() {
        let r = parse_release(ANSWER).unwrap();
        let url = |k: Kind| asset_for(&r, &k).map(|a| a.url.clone());
        assert_eq!(url(Kind::Android).as_deref(), Some("https://x/apk"));
        assert_eq!(url(Kind::AppImage("/a/s.AppImage".into())).as_deref(), Some("https://x/appimage"));
        assert_eq!(url(Kind::Pacman).as_deref(), Some("https://x/pacman"));
        assert_eq!(url(Kind::Deb).as_deref(), Some("https://x/deb"));
        assert_eq!(url(Kind::Rpm).as_deref(), Some("https://x/rpm"));
        assert_eq!(url(Kind::Flatpak).as_deref(), Some("https://x/flatpak"));
        assert_eq!(url(Kind::Other), None);
    }

    #[test]
    fn an_unsigned_apk_is_not_taken() {
        let r = parse_release(&ANSWER.replace("android-arm64.apk", "android-arm64-unsigned.apk")).unwrap();
        assert_eq!(asset_for(&r, &Kind::Android), None);
    }

    #[test]
    fn a_files_sum_is_found_by_its_name() {
        let sums = "ABC123  sergi-0.2.0-linux-x86_64.deb\ndef456 *sergi-0.2.0-android-arm64.apk\n";
        assert_eq!(sum_of(sums, "sergi-0.2.0-linux-x86_64.deb").as_deref(), Some("abc123"));
        assert_eq!(sum_of(sums, "sergi-0.2.0-android-arm64.apk").as_deref(), Some("def456"));
        assert_eq!(sum_of(sums, "sergi-0.2.0-linux-x86_64.rpm"), None);
    }

    fn probe_kind(env: &[(&str, &str)], pacman: bool, deb: bool, rpm: bool, exe: &str) -> Kind {
        let env: Vec<(String, String)> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let get = move |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        kind_of(&Probe { env: &get, pacman_has: &|| pacman, deb_has: &|| deb, rpm_has: &|| rpm, exe: PathBuf::from(exe) })
    }

    #[test]
    fn the_install_is_told_by_the_flatpak_the_appimage_or_the_package_database() {
        assert_eq!(probe_kind(&[("FLATPAK_ID", "com.plyg.sergi")], true, true, true, "/app/bin/sergi"), Kind::Flatpak);
        assert_eq!(
            probe_kind(&[("APPIMAGE", "/home/k/Sergi.AppImage")], false, false, false, "/tmp/.mount_x/usr/lib/sergi/sergi"),
            Kind::AppImage("/home/k/Sergi.AppImage".into())
        );
        assert_eq!(probe_kind(&[], true, false, false, "/usr/lib/sergi/sergi"), Kind::Pacman);
        assert_eq!(probe_kind(&[], false, true, false, "/usr/lib/sergi/sergi"), Kind::Deb);
        assert_eq!(probe_kind(&[], false, false, true, "/usr/lib/sergi/sergi"), Kind::Rpm);
        assert_eq!(probe_kind(&[], false, false, false, "/usr/lib/sergi/sergi"), Kind::Other);
    }

    #[test]
    fn a_copy_outside_usr_is_the_archives_or_a_build_even_with_a_package_installed() {
        assert_eq!(probe_kind(&[], true, true, true, "/home/k/sergi/sergi"), Kind::Other);
        assert_eq!(probe_kind(&[("APPIMAGE", "")], false, false, false, "/home/k/target/debug/sergi"), Kind::Other);
    }

    #[test]
    fn waiting_for_androids_permission_keeps_the_release_to_update_to() {
        let r = parse_release(ANSWER).unwrap();
        assert_eq!(Status::NeedsPermission(r.clone()).release(), Some(&r));
        assert_eq!(Status::Available(r.clone()).release(), Some(&r));
        assert_eq!(Status::Failed(Failure::Network).release(), None);
        assert!(!Status::NeedsPermission(r).busy());
    }

    #[test]
    fn only_the_packages_and_the_appimage_start_sergi_again() {
        assert!(Kind::AppImage("/a".into()).restarts());
        assert!(Kind::Pacman.restarts() && Kind::Deb.restarts() && Kind::Rpm.restarts());
        assert!(!Kind::Android.restarts() && !Kind::Flatpak.restarts() && !Kind::Other.restarts());
    }
}

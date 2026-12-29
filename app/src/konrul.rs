//! Konrul's local API (API 5, Konrul's `docs/desktop-api.md`): one JSON line a request and one an answer, over a
//! Unix socket on Linux and Konrul's provider on Android. Sending from Linux and looking through another device's
//! pictures go through it; Android's sending keeps the earlier contract (`sergi_index::konrul`).

use sergi_index::konrul::{KonrulStatus, Device, Transfer, TransferState};
use crate::json_fields::{flag, string, unsigned};
use kompoz::prelude::{Json, JsonArray, JsonElement, JsonObject, build_json_object};

/// The API's version these calls need (`media.*`, `files.read`, `files.stream`).
pub const API_VERSION: u32 = 5;

/// A request line.
pub fn request_line(id: u64, method: &str, params: JsonObject) -> String {
    build_json_object(|o| {
        o.put("id", id);
        o.put("method", method);
        o.put("params", params);
    })
    .to_string()
}

/// A request's parameters.
pub fn params(build: impl FnOnce(&mut kompoz::prelude::JsonObjectBuilder)) -> JsonObject {
    build_json_object(build)
}

/// An answer line's result, or its error code.
pub fn answer(line: &str) -> Result<JsonElement, String> {
    let v = Json.try_parse_to_json_element(line.trim()).map_err(|_| "bad_answer".to_string())?;
    if let Some(e) = v.get("error") {
        return Err(string(e.get("code")).unwrap_or("error").to_string());
    }
    v.get("result").cloned().ok_or_else(|| "bad_answer".to_string())
}

fn text(v: &JsonElement, key: &str) -> String {
    string(v.get(key)).unwrap_or_default().to_string()
}

fn number(v: &JsonElement, key: &str) -> u64 {
    unsigned(v.get(key)).unwrap_or(0)
}

fn yes(v: &JsonElement, key: &str) -> bool {
    flag(v.get(key)).unwrap_or(false)
}

/// Whether `status` (or `hello`) lists `feature` among what the Konrul asked can do (`files.stream.preview`: the
/// lighter copy of a computer's video).
pub fn offers(status: &JsonElement, feature: &str) -> bool {
    status.get("features").and_then(|f| f.as_array()).is_some_and(|a| a.iter().any(|f| string(Some(f)) == Some(feature)))
}

/// `status` and `devices` as Sergi's Konrul status.
pub fn status(status: &JsonElement, devices: &JsonElement) -> Option<KonrulStatus> {
    let api_version = number(status, "api_version") as u32;
    if api_version == 0 {
        return None;
    }
    let fling_target = Some(text(status, "fling_target")).filter(|s| !s.is_empty());
    let devices = devices
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|d| !text(d, "id").is_empty())
                .map(|d| Device { id: text(d, "id"), name: text(d, "name"), platform: text(d, "platform"), online: yes(d, "online"), takes_fling: yes(d, "takes_fling") })
                .collect()
        })
        .unwrap_or_default();
    Some(KonrulStatus { api_version, fling_target, devices })
}

/// A transfer row.
pub fn transfer(v: &JsonElement) -> Option<Transfer> {
    let id = text(v, "id");
    let state = match string(v.get("state"))? {
        "queued" => TransferState::Queued,
        "running" => TransferState::Running,
        "done" => TransferState::Done,
        "failed" => TransferState::Failed,
        "cancelled" => TransferState::Cancelled,
        _ => return None,
    };
    (!id.is_empty()).then(|| Transfer {
        id,
        name: text(v, "name"),
        files_done: number(v, "files_done") as u32,
        files_total: number(v, "files_total") as u32,
        bytes_done: number(v, "bytes_done"),
        bytes_total: number(v, "bytes_total"),
        state,
        error: Some(text(v, "error")).filter(|s| !s.is_empty()),
    })
}

/// A photo or video on another device.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteItem {
    /// As `media.list` gave it, given back to `media.thumb`.
    pub id: JsonElement,
    pub name: String,
    /// The device's own path, for `files.read`, `files.stream` and `files.get`.
    pub path: String,
    pub album: String,
    pub size: u64,
    pub date_ms: i64,
    pub video: bool,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
}

impl RemoteItem {
    /// A name for files kept of it here: its id's text, safe in a file name.
    pub fn key(&self) -> String {
        // (one known only by its path, another app's: a hash of it, a path being long)
        if self.id.is_null() {
            let hash = self.path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
            return format!("path-{hash:016x}");
        }
        let id = match self.id.as_primitive() {
            Some(p) if p.is_string() => p.content(),
            _ => self.id.to_string(),
        };
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
    }
}

/// A photo or video another app knows only by its path on the device (Raf's files): no id from `media.list`, so its
/// picture is asked for by path (`files.thumb`). `size` and `duration_ms` as the app gives them (0: unknown).
pub fn by_path(path: &str, size: u64, duration_ms: u64, video: bool) -> RemoteItem {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
    RemoteItem { id: JsonElement::default(), name, path: path.to_string(), album: String::new(), size, date_ms: 0, video, width: 0, height: 0, duration_ms }
}

/// What another plyGround app asks of Sergi through Konrul (`apps.send`'s body): show a picture of another device,
/// `{"sergi":1,"view_remote":{"device","path","type":"image"|"video","size"?,"duration_ms"?}}`; the device it is on and
/// the item.
pub fn view_remote(body: &str) -> Option<(String, RemoteItem)> {
    let v = Json.try_parse_to_json_element(body.trim()).ok()?;
    let ask = v.get("view_remote")?;
    let (device, path) = (text(ask, "device"), text(ask, "path"));
    if device.is_empty() || path.is_empty() {
        return None;
    }
    let video = string(ask.get("type")) == Some("video");
    Some((device, by_path(&path, number(ask, "size"), number(ask, "duration_ms"), video)))
}

/// An `apps.message` event line from Konrul asking Sergi to show a picture of another device (see [`view_remote`]).
pub fn message_asked(line: &str) -> Option<(String, RemoteItem)> {
    let v = Json.try_parse_to_json_element(line.trim()).ok()?;
    if string(v.get("event")) != Some("apps.message") {
        return None;
    }
    view_remote(&v.get("body")?.to_string())
}

/// Whether `key` (a device and path) was asked for to be shown within the last 10 s: Konrul may hand the same message
/// twice (Android: its broadcast, and held for Sergi's first call); `last` remembers the one before.
fn repeated(key: &str, now: std::time::Instant, last: &mut Option<(String, std::time::Instant)>) -> bool {
    let again = last.as_ref().is_some_and(|(k, at)| k == key && now.duration_since(*at) < std::time::Duration::from_secs(10));
    if !again {
        *last = Some((key.to_string(), now));
    }
    again
}

/// Whether another app's ask to show `item` of `device` is a new one (not the same message come twice).
pub fn first_ask(device: &str, item: &RemoteItem) -> bool {
    static LAST: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    !repeated(&format!("{device}\n{}", item.path), std::time::Instant::now(), &mut last)
}

/// A page of `media.list`.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub offset: usize,
    pub total: usize,
    pub items: Vec<RemoteItem>,
}

pub fn page(v: &JsonElement) -> Option<Page> {
    let items = v
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(|i| {
            Some(RemoteItem {
                id: i.get("id")?.clone(),
                name: text(i, "name"),
                path: text(i, "path"),
                album: text(i, "album"),
                size: number(i, "size"),
                date_ms: crate::json_fields::signed(i.get("date")).unwrap_or(0),
                video: yes(i, "video"),
                width: number(i, "width") as u32,
                height: number(i, "height") as u32,
                duration_ms: number(i, "duration"),
            })
        })
        .collect();
    Some(Page { offset: number(v, "offset") as usize, total: number(v, "total") as usize, items })
}

/// The next page's offset, if there is one.
pub fn next_offset(p: &Page) -> Option<usize> {
    let next = p.offset + p.items.len();
    (!p.items.is_empty() && next < p.total).then_some(next)
}

/// A base64 field's bytes (`media.thumb`'s `image`, `files.read`'s `data`).
pub fn base64(v: &JsonElement, key: &str) -> Option<Vec<u8>> {
    decode64(string(v.get(key))?)
}

fn decode64(s: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    }
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        match chunk.len() {
            4 => out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]),
            3 => out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8]),
            2 => out.push((n >> 16) as u8),
            _ => return None,
        }
    }
    Some(out)
}

// ---- "Paste from Konrul" (where `features` has `paste`) ----

/// The feature's name in `status`: `clip` and `paste` are there.
pub const PASTE: &str = "paste";

/// The kinds Sergi takes from Konrul's paste: photos and videos.
pub const PASTE_TYPES: [&str; 2] = ["image/", "video/"];

/// What Konrul would paste now (`clip`'s answer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    /// How many photos and videos.
    pub count: usize,
    /// Cut on the other device: taken off it once pasted.
    pub cut: bool,
    /// The files that came last to this computer (else those copied or cut in Konrul's Files on another device).
    pub received: bool,
}

/// `clip`'s answer; none where there is nothing to paste (the menu's item hidden).
pub fn clip(v: &JsonElement) -> Option<Clip> {
    let (source, count) = (text(v, "source"), number(v, "count") as usize);
    (!source.is_empty() && count > 0).then(|| Clip { count, cut: yes(v, "cut"), received: source == "received" })
}

/// `clip`'s parameters, and `paste`'s into `dir`: Sergi's kinds.
pub fn paste_params(dir: Option<&str>) -> JsonObject {
    params(|p| {
        if let Some(dir) = dir {
            p.put("dir", dir);
        }
        p.put("types", JsonArray::new(PASTE_TYPES.iter().map(|t| t.to_string()).collect::<Vec<_>>()));
    })
}

/// What Konrul would paste now, asked of it (on a worker thread); none where it has nothing, isn't running or is one
/// that can't paste yet.
pub fn read_clip() -> Option<Clip> {
    let status = call("status", params(|_| {})).ok()?;
    if !offers(&status, PASTE) {
        return None;
    }
    clip(&call("clip", paste_params(None)).ok()?)
}

/// Pastes what Konrul has into `dir` (a folder of this computer), in the background; Konrul tells the user when it is
/// done, or why it couldn't.
pub fn paste(dir: String) {
    std::thread::spawn(move || {
        if let Err(code) = call("paste", paste_params(Some(&dir))) {
            crate::platform::log(&format!("paste from Konrul: {code}"));
        }
    });
}

// ---- the connection ----

/// One request, its answer (on a worker thread: an answer from another device may take 20 s).
pub fn call(method: &str, params: JsonObject) -> Result<JsonElement, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let line = request_line(NEXT.fetch_add(1, Ordering::Relaxed), method, params);
    let back = crate::platform::bridge().konrul_call(&line).ok_or_else(|| "not_running".to_string())?;
    answer(&back)
}

/// Over Linux's socket: one connection a request.
#[cfg(unix)]
pub fn socket_call(line: &str) -> Option<String> {
    use std::io::{BufRead, BufReader, Write};
    let mut s = std::os::unix::net::UnixStream::connect(socket_path()).ok()?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok()?;
    s.write_all(line.as_bytes()).ok()?;
    s.write_all(b"\n").ok()?;
    // (events come on the same connection, `access` first: the answer is the line with an id)
    let mut reader = BufReader::new(s);
    loop {
        let mut back = String::new();
        if reader.read_line(&mut back).ok()? == 0 {
            return None;
        }
        if is_answer(&back) {
            return Some(back);
        }
        // (another app's message kept for Sergi by Konrul comes with its first request after Konrul started it)
        if let Some(x) = message_asked(&back).filter(|(d, i)| first_ask(d, i)) {
            asked().set(Some(x));
        }
    }
}

/// What another app asked Sergi to show through Konrul on a computer (Raf's picture of another device), until the UI
/// shows it.
pub fn asked() -> &'static kompoz::prelude::MutableState<Option<(String, RemoteItem)>> {
    static ASKED: std::sync::OnceLock<kompoz::prelude::MutableState<Option<(String, RemoteItem)>>> = std::sync::OnceLock::new();
    ASKED.get_or_init(|| kompoz::prelude::mutable_state_of(None))
}

/// On a computer: a connection to Konrul kept open while Sergi runs, for another app's messages (`apps.message`
/// comes on every connection Sergi has); opened again a few seconds after it closes (Konrul not running, restarted).
/// Android: its messages come through its receiver; one Konrul couldn't hand over as Sergi was closed (the phone's
/// system didn't start Sergi for its broadcast) Konrul keeps 15 s for Sergi's first call, read here from `events`.
#[cfg(not(all(unix, not(target_os = "android"))))]
pub fn listen() {
    std::thread::spawn(|| {
        let Ok(events) = call("events", params(|p| _ = p.put("wait_ms", 3000))) else { return };
        for e in events.as_array().map(|a| a.to_vec()).unwrap_or_default() {
            if let Some(x) = message_asked(&e.to_string()).filter(|(d, i)| first_ask(d, i)) {
                asked().set(Some(x));
            }
        }
    });
}

#[cfg(all(unix, not(target_os = "android")))]
pub fn listen() {
    use std::io::{BufRead, BufReader, Write};
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| loop {
            if let Ok(mut s) = std::os::unix::net::UnixStream::connect(socket_path()) {
                let hello = request_line(0, "status", params(|_| {}));
                if s.write_all(hello.as_bytes()).and_then(|_| s.write_all(b"\n")).is_ok() {
                    for line in BufReader::new(s).lines() {
                        let Ok(line) = line else { break };
                        if let Some(x) = message_asked(&line).filter(|(d, i)| first_ask(d, i)) {
                            asked().set(Some(x));
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
        });
    });
}

/// A line that answers a request (not an event).
pub fn is_answer(line: &str) -> bool {
    Json.try_parse_to_json_element(line.trim()).is_ok_and(|v| v.get("id").is_some())
}

/// Where Konrul's socket is on Linux.
pub fn socket_path() -> std::path::PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(d) => std::path::PathBuf::from(d).join("airlink-api.sock"),
        None => std::path::PathBuf::from(format!("/tmp/airlink-api-{}.sock", unsafe { libc_getuid() })),
    }
}

#[cfg(unix)]
unsafe fn libc_getuid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    unsafe { getuid() }
}

/// Konrul's status through the API.
pub fn read_status() -> Option<KonrulStatus> {
    let s = call("status", params(|_| {})).ok()?;
    let d = call("devices", params(|_| {})).ok()?;
    status(&s, &d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> JsonElement {
        Json.parse_to_json_element(text)
    }

    #[test]
    fn a_request_is_one_json_line() {
        let l = request_line(7, "media.list", params(|p| {
            p.put("device", "d1");
            p.put("offset", 0);
        }));
        assert!(!l.contains('\n'));
        assert_eq!(l, r#"{"id":7,"method":"media.list","params":{"device":"d1","offset":0}}"#);
    }

    #[test]
    fn answers_give_their_result_or_their_code() {
        assert_eq!(answer(r#"{"id":1,"result":{"x":2}}"#), Ok(json(r#"{"x":2}"#)));
        assert_eq!(answer(r#"{"id":1,"error":{"code":"not_shared"}}"#), Err("not_shared".into()));
        assert_eq!(answer("nonsense"), Err("bad_answer".into()));
    }

    #[test]
    fn what_konrul_can_do_is_read_by_name() {
        let s = json(r#"{ "api_version": 6, "features": ["apps.relay", "files.stream.preview"] }"#);
        assert!(offers(&s, "files.stream.preview"));
        assert!(!offers(&s, "files.search"));
        // (an older Konrul lists none)
        assert!(!offers(&json(r#"{ "api_version": 5 }"#), "files.stream.preview"));
    }

    #[test]
    fn what_konrul_would_paste_is_read_from_clip() {
        let copied = json(r#"{ "source": "copied", "device_id": "p1", "count": 3, "names": ["a.jpg", "b.jpg", "c.mp4"], "cut": true }"#);
        assert_eq!(clip(&copied), Some(Clip { count: 3, cut: true, received: false }));
        let received = json(r#"{ "source": "received", "device_id": "", "count": 1, "names": ["a.jpg"], "cut": false }"#);
        assert_eq!(clip(&received), Some(Clip { count: 1, cut: false, received: true }));
        // (nothing to paste: the menu's item stays hidden)
        assert_eq!(clip(&json(r#"{ "source": "", "device_id": "", "count": 0, "names": [], "cut": false }"#)), None);
        assert_eq!(clip(&json(r#"{ "source": "copied", "count": 0 }"#)), None);
        assert_eq!(clip(&json("{}")), None);
    }

    #[test]
    fn sergi_asks_for_photos_and_videos_only() {
        assert_eq!(paste_params(None).to_string(), r#"{"types":["image/","video/"]}"#);
        assert_eq!(paste_params(Some("/home/me/Pictures")).to_string(), r#"{"dir":"/home/me/Pictures","types":["image/","video/"]}"#);
    }

    #[test]
    fn status_and_devices() {
        let s = status(
            &json(r#"{ "api_version": 5, "ready": true, "device_id": "me", "name": "pc", "platform": "linux", "fling_target": "" }"#),
            &json(r#"[{ "id": "p1", "name": "Phone", "platform": "android", "online": true, "takes_fling": false }]"#),
        )
        .unwrap();
        assert_eq!(s.api_version, 5);
        assert_eq!(s.fling_target, None);
        assert_eq!(s.devices.len(), 1);
        assert!(s.devices[0].online && s.devices[0].is_phone());
        assert_eq!(status(&json("{}"), &json("[]")), None);
    }

    #[test]
    fn a_transfer_row() {
        let t = transfer(&json(r#"{
            "id": "t1", "device_id": "p1", "name": "a.jpg", "files_done": 1, "files_total": 2,
            "bytes_done": 50, "bytes_total": 100, "state": "running", "error": "", "direction": "outgoing", "origin": "api"
        }"#))
        .unwrap();
        assert_eq!((t.id.as_str(), t.files_total, t.state, t.error.as_deref()), ("t1", 2, TransferState::Running, None));
        assert_eq!(t.fraction(), Some(0.5));
        assert!(transfer(&json(r#"{ "id": "t1", "state": "odd" }"#)).is_none());
    }

    #[test]
    fn a_page_of_pictures_and_the_next_one() {
        let p = page(&json(r#"{ "offset": 0, "total": 121, "items": [
            { "id": 42, "name": "a.jpg", "path": "/sdcard/DCIM/a.jpg", "album": "Camera", "size": 10, "date": 1700000000000,
              "video": false, "width": 4000, "height": 3000, "duration": 0 },
            { "id": "v/7", "name": "b.mp4", "path": "/home/k/Videos/b.mp4", "album": "Videos", "size": 20, "date": 1,
              "video": true, "width": 0, "height": 0, "duration": 0 }
        ]}"#))
        .unwrap();
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].id, json("42"));
        assert_eq!(p.items[0].date_ms, 1_700_000_000_000);
        assert_eq!(p.items[0].key(), "42");
        assert_eq!(p.items[1].key(), "v_7");
        assert!(p.items[1].video);
        assert_eq!(next_offset(&p), Some(2));
        assert_eq!(next_offset(&Page { offset: 120, total: 121, items: vec![p.items[0].clone()] }), None);
    }

    #[test]
    fn events_are_not_answers() {
        assert!(!is_answer(r#"{"event":"access","state":"granted"}"#));
        assert!(is_answer(r#"{"id":3,"result":{}}"#));
        assert!(!is_answer("half a li"));
    }

    #[test]
    fn base64_fields() {
        assert_eq!(base64(&json(r#"{ "image": "aGVsbG8=" }"#), "image"), Some(b"hello".to_vec()));
        assert_eq!(base64(&json(r#"{ "data": "aGk" }"#), "data"), Some(b"hi".to_vec()));
        assert_eq!(base64(&json(r#"{ "data": "" }"#), "data"), Some(Vec::new()));
        assert_eq!(base64(&json(r#"{ "data": "@@" }"#), "data"), None);
    }

    #[test]
    fn another_app_asks_through_konrul_to_show_a_picture_of_another_device() {
        let (device, item) = view_remote(r#"{"sergi":1,"view_remote":{"device":"75ec","path":"/home/k/a.jpg","type":"image","size":900}}"#).unwrap();
        assert_eq!(device, "75ec");
        assert_eq!((item.path.as_str(), item.name.as_str(), item.size, item.video), ("/home/k/a.jpg", "a.jpg", 900, false));
        let (_, v) = view_remote(r#"{"sergi":1,"view_remote":{"device":"75ec","path":"/v/gezi.mp4","type":"video","duration_ms":64000}}"#).unwrap();
        assert!(v.video);
        assert_eq!((v.size, v.duration_ms), (0, 64_000));
        // (something else, or one missing what it needs: nothing)
        assert!(view_remote(r#"{"tini":1,"play":"x"}"#).is_none());
        assert!(view_remote(r#"{"sergi":1,"view_remote":{"device":"75ec","type":"image"}}"#).is_none());
        assert!(view_remote(r#"{"sergi":1,"view_remote":{"device":"","path":"/a.jpg","type":"image"}}"#).is_none());
        assert!(view_remote("not json").is_none());
    }

    #[test]
    fn a_message_event_from_konrul_carries_what_to_show() {
        let line = r#"{"event":"apps.message","device":"ph1","app":"raf","body":{"sergi":1,"view_remote":{"device":"75ec","path":"/a/b.png","type":"image"}}}"#;
        let (device, item) = message_asked(line).unwrap();
        assert_eq!((device.as_str(), item.name.as_str()), ("75ec", "b.png"));
        // (another event, an answer, another app's message: nothing)
        assert!(message_asked(r#"{"event":"devices","devices":[]}"#).is_none());
        assert!(message_asked(r#"{"id":3,"result":{}}"#).is_none());
        assert!(message_asked(r#"{"event":"apps.message","device":"ph1","app":"raf","body":{"tini":1,"play":"x"}}"#).is_none());
    }

    #[test]
    fn the_same_picture_asked_for_twice_at_once_is_shown_once() {
        let t = std::time::Instant::now();
        let s = std::time::Duration::from_secs(1);
        let mut last = None;
        assert!(!repeated("pc/a.jpg", t, &mut last));
        assert!(repeated("pc/a.jpg", t + 3 * s, &mut last));
        assert!(!repeated("pc/b.jpg", t + 4 * s, &mut last));
        // (asked for again later: shown again)
        assert!(!repeated("pc/b.jpg", t + 30 * s, &mut last));
    }

    #[test]
    fn a_picture_known_only_by_its_path_is_named_and_kept_by_it() {
        let a = by_path("/home/k/Resimler/Tatil 2026/deniz.jpg", 4_000_000, 0, false);
        assert_eq!(a.name, "deniz.jpg");
        assert_eq!(a.path, "/home/k/Resimler/Tatil 2026/deniz.jpg");
        assert_eq!(a.size, 4_000_000);
        assert!(!a.video);
        // (its files in the cache: a name of its own, safe and short, whatever the path)
        let key = a.key();
        assert!(!key.is_empty() && key.len() <= 40, "{key}");
        assert!(key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{key}");
        assert_eq!(by_path("/home/k/Resimler/Tatil 2026/deniz.jpg", 1, 0, false).key(), key);
        assert_ne!(by_path("/home/k/Resimler/Tatil 2026/kum.jpg", 1, 0, false).key(), key);
        assert_ne!(by_path(&format!("/{}", "a/".repeat(200)), 1, 0, false).key(), key);
        let v = by_path("C:\\Videolar\\gezi.mp4", 0, 64_000, true);
        assert_eq!(v.name, "gezi.mp4");
        assert_eq!(v.duration_ms, 64_000);
        assert!(v.video);
    }
}

/// The last send started here through the API (Linux): its transfer's id, followed by the UI until it ends.
pub fn sent() -> &'static kompoz::prelude::MutableState<Option<String>> {
    static SENT: std::sync::OnceLock<kompoz::prelude::MutableState<Option<String>>> = std::sync::OnceLock::new();
    SENT.get_or_init(|| kompoz::prelude::mutable_state_of(None))
}

/// Sends files to a device (`None`: Konrul's own choice), in the background.
pub fn send(paths: Vec<String>, device: Option<String>) {
    std::thread::spawn(move || {
        let p = params(|p| {
            p.put("device", device.unwrap_or_default());
            p.put("paths", JsonArray::new(paths));
        });
        if let Ok(r) = call("send", p) {
            let id = text(&r, "transfer_id");
            if !id.is_empty() {
                sent().set(Some(id));
            }
        }
    });
}

/// A transfer's row, from `transfers`.
pub fn read_transfer(id: &str) -> Option<Transfer> {
    call("transfers", params(|_| {})).ok()?.as_array()?.iter().filter_map(transfer).find(|t| t.id == id)
}

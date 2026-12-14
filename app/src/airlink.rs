//! AirLink's local API (API 5, AirLink's `docs/desktop-api.md`): one JSON line a request and one an answer, over a
//! Unix socket on Linux and AirLink's provider on Android. Sending from Linux and looking through another device's
//! pictures go through it; Android's sending keeps the earlier contract (`gallery_index::airlink`).

use gallery_index::airlink::{AirLinkStatus, Device, Transfer, TransferState};
use serde_json::{Value, json};

/// The API's version these calls need (`media.*`, `files.read`, `files.stream`).
pub const API_VERSION: u32 = 5;

/// A request line.
pub fn request_line(id: u64, method: &str, params: Value) -> String {
    json!({ "id": id, "method": method, "params": params }).to_string()
}

/// An answer line's result, or its error code.
pub fn answer(line: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(line.trim()).map_err(|_| "bad_answer".to_string())?;
    if let Some(e) = v.get("error") {
        return Err(e.get("code").and_then(Value::as_str).unwrap_or("error").to_string());
    }
    v.get("result").cloned().ok_or_else(|| "bad_answer".to_string())
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn number(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `status` and `devices` as Sergi's AirLink status.
pub fn status(status: &Value, devices: &Value) -> Option<AirLinkStatus> {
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
                .map(|d| Device { id: text(d, "id"), name: text(d, "name"), platform: text(d, "platform"), online: flag(d, "online"), takes_fling: flag(d, "takes_fling") })
                .collect()
        })
        .unwrap_or_default();
    Some(AirLinkStatus { api_version, fling_target, devices })
}

/// A transfer row.
pub fn transfer(v: &Value) -> Option<Transfer> {
    let id = text(v, "id");
    let state = match v.get("state")?.as_str()? {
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
    pub id: Value,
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
        let id = match &self.id {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
    }
}

/// A page of `media.list`.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub offset: usize,
    pub total: usize,
    pub items: Vec<RemoteItem>,
}

pub fn page(v: &Value) -> Option<Page> {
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
                date_ms: i.get("date").and_then(Value::as_i64).unwrap_or(0),
                video: flag(i, "video"),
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
pub fn base64(v: &Value, key: &str) -> Option<Vec<u8>> {
    decode64(v.get(key)?.as_str()?)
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

// ---- the connection ----

/// One request, its answer (on a worker thread: an answer from another device may take 20 s).
pub fn call(method: &str, params: Value) -> Result<Value, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let line = request_line(NEXT.fetch_add(1, Ordering::Relaxed), method, params);
    let back = crate::platform::bridge().airlink_call(&line).ok_or_else(|| "not_running".to_string())?;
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
    }
}

/// A line that answers a request (not an event).
pub fn is_answer(line: &str) -> bool {
    serde_json::from_str::<Value>(line.trim()).is_ok_and(|v| v.get("id").is_some())
}

/// Where AirLink's socket is on Linux.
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

/// AirLink's status through the API.
pub fn read_status() -> Option<AirLinkStatus> {
    let s = call("status", json!({})).ok()?;
    let d = call("devices", json!({})).ok()?;
    status(&s, &d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_one_json_line() {
        let l = request_line(7, "media.list", json!({ "device": "d1", "offset": 0 }));
        assert!(!l.contains('\n'));
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["id"], 7);
        assert_eq!(v["method"], "media.list");
        assert_eq!(v["params"]["device"], "d1");
    }

    #[test]
    fn answers_give_their_result_or_their_code() {
        assert_eq!(answer(r#"{"id":1,"result":{"x":2}}"#), Ok(json!({ "x": 2 })));
        assert_eq!(answer(r#"{"id":1,"error":{"code":"not_shared"}}"#), Err("not_shared".into()));
        assert_eq!(answer("nonsense"), Err("bad_answer".into()));
    }

    #[test]
    fn status_and_devices() {
        let s = status(
            &json!({ "api_version": 5, "ready": true, "device_id": "me", "name": "pc", "platform": "linux", "fling_target": "" }),
            &json!([{ "id": "p1", "name": "Phone", "platform": "android", "online": true, "takes_fling": false }]),
        )
        .unwrap();
        assert_eq!(s.api_version, 5);
        assert_eq!(s.fling_target, None);
        assert_eq!(s.devices.len(), 1);
        assert!(s.devices[0].online && s.devices[0].is_phone());
        assert_eq!(status(&json!({}), &json!([])), None);
    }

    #[test]
    fn a_transfer_row() {
        let t = transfer(&json!({
            "id": "t1", "device_id": "p1", "name": "a.jpg", "files_done": 1, "files_total": 2,
            "bytes_done": 50, "bytes_total": 100, "state": "running", "error": "", "direction": "outgoing", "origin": "api"
        }))
        .unwrap();
        assert_eq!((t.id.as_str(), t.files_total, t.state, t.error.as_deref()), ("t1", 2, TransferState::Running, None));
        assert_eq!(t.fraction(), Some(0.5));
        assert!(transfer(&json!({ "id": "t1", "state": "odd" })).is_none());
    }

    #[test]
    fn a_page_of_pictures_and_the_next_one() {
        let p = page(&json!({ "offset": 0, "total": 121, "items": [
            { "id": 42, "name": "a.jpg", "path": "/sdcard/DCIM/a.jpg", "album": "Camera", "size": 10, "date": 1700000000000i64,
              "video": false, "width": 4000, "height": 3000, "duration": 0 },
            { "id": "v/7", "name": "b.mp4", "path": "/home/k/Videos/b.mp4", "album": "Videos", "size": 20, "date": 1,
              "video": true, "width": 0, "height": 0, "duration": 0 }
        ]}))
        .unwrap();
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].id, json!(42));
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
        assert_eq!(base64(&json!({ "image": "aGVsbG8=" }), "image"), Some(b"hello".to_vec()));
        assert_eq!(base64(&json!({ "data": "aGk" }), "data"), Some(b"hi".to_vec()));
        assert_eq!(base64(&json!({ "data": "" }), "data"), Some(Vec::new()));
        assert_eq!(base64(&json!({ "data": "@@" }), "data"), None);
    }
}

/// The last send started here through the API (Linux): its transfer's id, followed by the UI until it ends.
pub fn sent() -> &'static kompoz::prelude::MutableState<Option<String>> {
    static SENT: std::sync::OnceLock<kompoz::prelude::MutableState<Option<String>>> = std::sync::OnceLock::new();
    SENT.get_or_init(|| kompoz::prelude::mutable_state_of(None))
}

/// Sends files to a device (`None`: AirLink's own choice), in the background.
pub fn send(paths: Vec<String>, device: Option<String>) {
    std::thread::spawn(move || {
        if let Ok(r) = call("send", json!({ "device": device.unwrap_or_default(), "paths": paths })) {
            let id = text(&r, "transfer_id");
            if !id.is_empty() {
                sent().set(Some(id));
            }
        }
    });
}

/// A transfer's row, from `transfers`.
pub fn read_transfer(id: &str) -> Option<Transfer> {
    call("transfers", json!({})).ok()?.as_array()?.iter().filter_map(transfer).find(|t| t.id == id)
}

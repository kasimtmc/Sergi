//! What Gallery knows of AirLink (docs/airlink-contract.md): the status and the paired devices (computers and, since API 4, phones), as the Kotlin
//! side reads them from AirLink's provider, in rows: the first `api_version\tfling_target\t` (empty when none), then
//! one `id\tname\tplatform\tonline\ttakes_fling` per device. No rows: AirLink isn't there (or can't be read).

/// The contract's version Gallery speaks.
pub const API_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub online: bool,
    pub takes_fling: bool,
}

impl Device {
    /// A paired phone (API 4), not a computer.
    pub fn is_phone(&self) -> bool {
        self.platform == "android"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirLinkStatus {
    pub api_version: u32,
    pub fling_target: Option<String>,
    pub devices: Vec<Device>,
}

/// AirLink's status, or `None` if it isn't there or speaks an older contract.
pub fn parse_status(text: &str) -> Option<AirLinkStatus> {
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next()?.split('\t').collect();
    let api_version: u32 = head.first()?.parse().ok()?;
    if api_version < API_VERSION {
        return None;
    }
    let fling_target = head.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from);
    let devices = lines
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 5 && !f[0].is_empty()).then(|| Device {
                id: f[0].into(),
                name: f[1].into(),
                platform: f[2].into(),
                online: f[3] == "1",
                takes_fling: f[4] == "1",
            })
        })
        .collect();
    Some(AirLinkStatus { api_version, fling_target, devices })
}

/// What "Send to device" does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendTarget {
    /// No paired device: no button.
    Hidden,
    /// One device online: straight to it.
    Direct(String),
    /// Several online: the user picks.
    Pick,
    /// None online: AirLink's own choice (its fling target), which says why if it can't.
    Fallback,
}

pub fn send_target(s: &AirLinkStatus) -> SendTarget {
    if s.devices.is_empty() {
        return SendTarget::Hidden;
    }
    let online: Vec<&Device> = s.devices.iter().filter(|c| c.online).collect();
    match online.as_slice() {
        [] => SendTarget::Fallback,
        [one] => SendTarget::Direct(one.id.clone()),
        _ => SendTarget::Pick,
    }
}

/// What "Send to device" does when the user chose a device in the settings: straight to it, also when none is
/// online (AirLink says it isn't); asked if it is offline but another is online (never sent to that one unasked). As
/// [`send_target`] without a choice, or when that device isn't paired any more.
pub fn send_target_to(s: &AirLinkStatus, chosen: Option<&str>) -> SendTarget {
    match s.devices.iter().find(|c| Some(c.id.as_str()) == chosen) {
        None => send_target(s),
        Some(c) if c.online || !s.devices.iter().any(|o| o.online) => SendTarget::Direct(c.id.clone()),
        Some(_) => SendTarget::Pick,
    }
}

/// The contract's version that has a send's progress (§3a).
pub const PROGRESS_VERSION: u32 = 2;

impl AirLinkStatus {
    /// AirLink tells a send's progress (else only its own notification shows it).
    pub fn has_progress(&self) -> bool {
        self.api_version >= PROGRESS_VERSION
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// A send's progress, as the Kotlin side reads AirLink's `/transfers/<id>` row:
/// `id\tname\tfiles_done\tfiles_total\tbytes_done\tbytes_total\tstate\terror`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub id: String,
    pub name: String,
    pub files_done: u32,
    pub files_total: u32,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub state: TransferState,
    pub error: Option<String>,
}

impl Transfer {
    /// 0..=1, or `None` while the size isn't known or nothing moves yet (waiting for the other device).
    pub fn fraction(&self) -> Option<f32> {
        (self.bytes_total > 0 && !self.awaits_approval()).then(|| (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32)
    }

    /// Queued: the other device hasn't accepted yet (a phone that doesn't trust this one asks its user first).
    pub fn awaits_approval(&self) -> bool {
        self.state == TransferState::Queued
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, TransferState::Done | TransferState::Failed | TransferState::Cancelled)
    }
}

pub fn parse_transfer(text: &str) -> Option<Transfer> {
    let line = text.lines().next()?;
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 7 || f[0].is_empty() {
        return None;
    }
    let state = match f[6] {
        "queued" => TransferState::Queued,
        "running" => TransferState::Running,
        "done" => TransferState::Done,
        "failed" => TransferState::Failed,
        "cancelled" => TransferState::Cancelled,
        _ => return None,
    };
    Some(Transfer {
        id: f[0].into(),
        name: f[1].into(),
        files_done: f[2].parse().ok()?,
        files_total: f[3].parse().ok()?,
        bytes_done: f[4].parse().ok()?,
        bytes_total: f[5].parse().ok()?,
        state,
        error: f.get(7).map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from),
    })
}

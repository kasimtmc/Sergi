//! What Sergi knows of Konrul (docs/konrul-contract.md): the status and the paired devices (computers and, since API
//! 4, phones), and a send's progress, as Sergi reads them through Konrul's API.

/// The contract's version Sergi speaks.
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
pub struct KonrulStatus {
    pub api_version: u32,
    pub fling_target: Option<String>,
    pub devices: Vec<Device>,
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
    /// None online: Konrul's own choice (its fling target), which says why if it can't.
    Fallback,
}

pub fn send_target(s: &KonrulStatus) -> SendTarget {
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
/// online (Konrul says it isn't); asked if it is offline but another is online (never sent to that one unasked). As
/// [`send_target`] without a choice, or when that device isn't paired any more.
pub fn send_target_to(s: &KonrulStatus, chosen: Option<&str>) -> SendTarget {
    match s.devices.iter().find(|c| Some(c.id.as_str()) == chosen) {
        None => send_target(s),
        Some(c) if c.online || !s.devices.iter().any(|o| o.online) => SendTarget::Direct(c.id.clone()),
        Some(_) => SendTarget::Pick,
    }
}

/// The contract's version that has a send's progress (§3a).
pub const PROGRESS_VERSION: u32 = 2;

impl KonrulStatus {
    /// Konrul tells a send's progress (else only its own notification shows it).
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

/// A send's progress, as Konrul's API tells it.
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

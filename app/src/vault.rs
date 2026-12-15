//! The hidden albums' area and its lock. The area is over the other screens (`ui/hidden.rs`); it opens after the
//! user's own PIN or the phone's lock (fingerprint, face, PIN, pattern), and locks again as the app leaves the screen.
//! The lock guards the area in Gallery only; the files stay where they are unless the user has them encrypted too
//! (`safe.rs`).
//!
//! The PIN is kept as a salted Argon2id hash (19 MiB, 2 passes, 1 lane: costs written beside it) in the app's own files
//! (`lock.txt`) with the wrong tries, so closing the app doesn't give new ones. A PIN kept before as a salted, many
//! times repeated SHA-256 still opens, and is kept anew with Argon2id the first time it is typed right.
//!
//! ```text
//! argon2id <memory KiB>,<passes>,<lanes> <salt> <hash> <wrong> <until>
//! <salt> <hash> <wrong> <until>                                          (before Argon2id)
//! ```

use crate::platform::{self, bridge};
use crate::settings::{self, LockWith};
use kompoz::prelude::*;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many digits a PIN has.
pub const PIN_LENGTH: RangeInclusive<usize> = 4..=8;
/// Wrong tries in a row before waiting.
const FREE_TRIES: u32 = 5;
/// The repeated SHA-256 of PINs kept before Argon2id.
const ROUNDS: u32 = 100_000;
/// Argon2id's costs for a new PIN: OWASP's least for it (19 MiB, 2 passes), about a tenth of a second on a phone.
const ARGON2: Kdf = Kdf::Argon2id { memory_kib: 19_456, passes: 2, lanes: 1 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Closed,
    /// Asked to open: only the lock shows, the area isn't there yet.
    Asking,
    Open,
    /// Open, then the app was left: the lock over it, what was being done still there.
    Locked,
}

/// What opens the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// The user turned the lock off.
    Off,
    /// The lock is on but there is nothing to ask for yet: no PIN made, or the phone has no lock any more.
    Missing,
    Pin,
    Phone,
}

fn state() -> &'static MutableState<Area> {
    static STATE: OnceLock<MutableState<Area>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(Area::Closed))
}

/// The area now (a state: the UI follows it).
pub fn area() -> Area {
    state().get()
}

fn go(to: Area) {
    state().set(to);
    match to {
        Area::Open => crate::safe::opened(),
        Area::Closed => crate::safe::closed(),
        Area::Asking | Area::Locked => {}
    }
    // AirLink's fling gets nothing from behind the lock
    platform::tell_shown();
}

pub fn guard() -> Guard {
    let s = settings::get();
    match s.lock_with {
        _ if !s.lock => Guard::Off,
        LockWith::Own if has_pin() => Guard::Pin,
        LockWith::Phone if crate::lock::ready() => Guard::Phone,
        _ => Guard::Missing,
    }
}

fn guarded() -> bool {
    matches!(guard(), Guard::Pin | Guard::Phone)
}

/// Whether the area was opened for its settings (else for the albums).
static FOR_SETTINGS: AtomicBool = AtomicBool::new(false);

pub fn for_settings() -> bool {
    FOR_SETTINGS.load(Ordering::Relaxed)
}

/// The user goes to the hidden albums.
pub fn enter() {
    FOR_SETTINGS.store(false, Ordering::Relaxed);
    ask_or_open();
}

/// The user goes to the hidden albums' settings.
pub fn enter_settings() {
    FOR_SETTINGS.store(true, Ordering::Relaxed);
    ask_or_open();
}

fn ask_or_open() {
    go(if guarded() { Area::Asking } else { Area::Open });
}

pub fn unlocked() {
    if area() != Area::Closed {
        go(Area::Open);
    }
}

pub fn leave() {
    if area() != Area::Closed {
        go(Area::Closed);
    }
}

/// The app left the screen.
pub fn app_stopped() {
    if area() == Area::Open && guarded() {
        go(Area::Locked);
    }
}

// ---- the PIN ----

/// How a PIN was made into its hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kdf {
    /// Before Argon2id: read, never written.
    Sha256Rounds,
    Argon2id { memory_kib: u32, passes: u32, lanes: u32 },
}

impl Kdf {
    fn params(self) -> Option<argon2::Params> {
        match self {
            Kdf::Sha256Rounds => None,
            Kdf::Argon2id { memory_kib, passes, lanes } => argon2::Params::new(memory_kib, passes, lanes, Some(32)).ok(),
        }
    }

    fn parse(text: &str) -> Option<Kdf> {
        let mut n = text.split(',').map(|n| n.parse::<u32>().ok());
        let kdf = Kdf::Argon2id { memory_kib: n.next()??, passes: n.next()??, lanes: n.next()?? };
        (n.next().is_none() && kdf.params().is_some()).then_some(kdf)
    }

    /// The PIN's hash, as hex; None if the costs can't be (a broken file).
    fn hash(self, salt: &str, pin: &str) -> Option<String> {
        let Some(params) = self.params() else { return Some(sha_rounds(salt, pin)) };
        let mut out = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(pin.as_bytes(), salt.as_bytes(), &mut out)
            .ok()?;
        let hex = out.iter().map(|b| format!("{b:02x}")).collect();
        out.zeroize();
        Some(hex)
    }
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    kdf: Kdf,
    salt: String,
    hash: String,
    /// Wrong tries in a row.
    wrong: u32,
    /// No try before this time (ms since 1970).
    until: i64,
}

impl Kept {
    fn parse(text: &str) -> Option<Kept> {
        let mut f = text.split_whitespace().peekable();
        let kdf = match f.peek()? {
            &"argon2id" => {
                f.next();
                Kdf::parse(f.next()?)?
            }
            _ => Kdf::Sha256Rounds,
        };
        let (salt, hash) = (f.next()?, f.next()?);
        let k = Kept { kdf, salt: salt.into(), hash: hash.into(), wrong: f.next()?.parse().ok()?, until: f.next()?.parse().ok()? };
        (is_hex(salt, 32) && is_hex(hash, 64) && f.next().is_none()).then_some(k)
    }

    fn write(&self, file: &Path) -> bool {
        let kdf = match self.kdf {
            Kdf::Sha256Rounds => String::new(),
            Kdf::Argon2id { memory_kib, passes, lanes } => format!("argon2id {memory_kib},{passes},{lanes} "),
        };
        let tmp = file.with_extension("part");
        file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::write(&tmp, format!("{kdf}{} {} {} {}\n", self.salt, self.hash, self.wrong, self.until)).is_ok()
            && std::fs::rename(&tmp, file).is_ok()
    }

    /// A new salt and the PIN's hash with today's costs; none if the system's random numbers can't be had.
    fn new(pin: &str) -> Option<Kept> {
        let salt = new_salt()?;
        Some(Kept { kdf: ARGON2, hash: ARGON2.hash(&salt, pin)?, salt, wrong: 0, until: 0 })
    }
}

fn file() -> PathBuf {
    bridge().data_dir().join("lock.txt")
}

fn read(file: &Path) -> Option<Kept> {
    Kept::parse(&std::fs::read_to_string(file).ok()?)
}

fn sha_rounds(salt: &str, pin: &str) -> String {
    let mut h = Sha256::digest(format!("{salt}:{pin}"));
    for _ in 0..ROUNDS {
        h = Sha256::new().chain_update(h).chain_update(salt).finalize();
    }
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// 16 bytes from the system's random numbers, as hex; none if they can't be had.
fn new_salt() -> Option<String> {
    let bytes: [u8; 16] = gallery_vault::random().ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// How long to wait after `wrong` wrong tries in a row: nothing for the first ones, then 30 s, doubling up to an hour.
fn wait_ms(wrong: u32) -> i64 {
    if wrong < FREE_TRIES { 0 } else { (30_000i64 << (wrong - FREE_TRIES).min(7)).min(3_600_000) }
}

pub fn valid(pin: &str) -> bool {
    PIN_LENGTH.contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

pub fn has_pin() -> bool {
    read(&file()).is_some()
}

/// The PIN forgotten (the recovery code was right): the area opens without one until a new one is made.
pub fn forget_pin() {
    let _ = std::fs::remove_file(file());
}

fn set_pin_in(file: &Path, pin: &str) -> bool {
    valid(pin) && Kept::new(pin).is_some_and(|k| k.write(file))
}

/// Keeps a new PIN; false if it couldn't be written.
pub fn set_pin(pin: &str) -> bool {
    set_pin_in(&file(), pin)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    Right,
    Wrong,
    /// Too many wrong ones: not looked at.
    Wait,
}

fn try_in(file: &Path, pin: &str, now: i64) -> Try {
    let Some(k) = read(file) else { return Try::Wrong };
    if now < k.until {
        return Try::Wait;
    }
    // (counted before it is looked at: closing the app in between doesn't save the try)
    let wrong = k.wrong.saturating_add(1);
    if !(Kept { wrong, until: now + wait_ms(wrong), ..k.clone() }).write(file) {
        return Try::Wrong;
    }
    if k.kdf.hash(&k.salt, pin).as_ref() != Some(&k.hash) {
        return Try::Wrong;
    }
    // (an old PIN kept anew with today's costs, now that it is known)
    let anew = (k.kdf != ARGON2).then(|| Kept::new(pin)).flatten();
    anew.unwrap_or(Kept { wrong: 0, until: 0, ..k }).write(file);
    Try::Right
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn try_pin(pin: &str) -> Try {
    try_in(&file(), pin, now_ms())
}

/// Seconds until the next try is taken.
pub fn wait_seconds() -> i64 {
    read(&file()).map_or(0, |k| (k.until - now_ms() + 999).max(0) / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gallery-lock-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("lock.txt")
    }

    #[test]
    fn a_salt_is_sixteen_random_bytes() {
        let (a, b) = (new_salt().unwrap(), new_salt().unwrap());
        assert!(a.len() == 32 && a.bytes().all(|c| c.is_ascii_hexdigit()), "{a}");
        assert_ne!(a, b);
    }

    #[test]
    fn pins_are_four_to_eight_digits() {
        assert!(!valid("123") && valid("1234") && valid("12345678") && !valid("123456789") && !valid("12a4") && !valid("١٢٣٤"));
    }

    #[test]
    fn the_right_pin_opens_and_the_file_does_not_hold_it() {
        let f = temp("right");
        assert!(!set_pin_in(&f, "12"));
        assert!(set_pin_in(&f, "48151623"));
        assert!(!std::fs::read_to_string(&f).unwrap().contains("48151623"));
        assert_eq!(try_in(&f, "48151624", 0), Try::Wrong);
        assert_eq!(try_in(&f, "48151623", 0), Try::Right);
        assert_eq!(read(&f).unwrap().wrong, 0);
    }

    #[test]
    fn wrong_tries_wait_longer_and_longer() {
        let f = temp("wrong");
        set_pin_in(&f, "1234");
        for _ in 0..5 {
            assert_eq!(try_in(&f, "0000", 1000), Try::Wrong);
        }
        // the right one isn't looked at either while waiting
        assert_eq!(try_in(&f, "1234", 30_999), Try::Wait);
        assert_eq!(try_in(&f, "0000", 31_000), Try::Wrong);
        assert_eq!(try_in(&f, "1234", 90_999), Try::Wait);
        assert_eq!(try_in(&f, "1234", 91_000), Try::Right);
        assert_eq!((wait_ms(4), wait_ms(5), wait_ms(6), wait_ms(1000)), (0, 30_000, 60_000, 3_600_000));
    }

    /// A PIN kept as before Argon2id: the salt, the repeated SHA-256, the tries.
    fn old_pin(f: &Path, pin: &str) {
        let salt = new_salt().unwrap();
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, format!("{salt} {} 0 0\n", sha_rounds(&salt, pin))).unwrap();
    }

    #[test]
    fn a_new_pin_is_kept_with_argon2id_and_its_costs() {
        let f = temp("argon");
        assert!(set_pin_in(&f, "2468"));
        let text = std::fs::read_to_string(&f).unwrap();
        let fields: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(fields.len(), 6, "{text}");
        assert_eq!(fields[..2], ["argon2id", "19456,2,1"]);
        assert_eq!(read(&f).unwrap().kdf, Kdf::Argon2id { memory_kib: 19_456, passes: 2, lanes: 1 });
        assert_eq!(try_in(&f, "2468", 0), Try::Right);
    }

    #[test]
    fn an_old_pin_still_opens_and_is_kept_anew_when_right() {
        let f = temp("old");
        old_pin(&f, "13579");
        assert_eq!(read(&f).unwrap().kdf, Kdf::Sha256Rounds);
        // a wrong one leaves it as it was, only counted
        assert_eq!(try_in(&f, "97531", 0), Try::Wrong);
        assert_eq!((read(&f).unwrap().kdf, read(&f).unwrap().wrong), (Kdf::Sha256Rounds, 1));
        assert_eq!(try_in(&f, "13579", 0), Try::Right);
        let k = read(&f).unwrap();
        assert!(matches!(k.kdf, Kdf::Argon2id { .. }) && k.wrong == 0, "{k:?}");
        assert!(!std::fs::read_to_string(&f).unwrap().contains("13579"));
        assert_eq!(try_in(&f, "97531", 0), Try::Wrong);
        assert_eq!(try_in(&f, "13579", 0), Try::Right);
    }

    #[test]
    fn a_broken_lock_file_opens_nothing() {
        let f = temp("broken");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        for text in ["", "argon2id", "argon2id 19456,2,1 00 00 0", "argon2id x,2,1 00 00 0 0", "argon2id 1,2,1 00 00 0 0", "scrypt 1,2,3 00 00 0 0"] {
            std::fs::write(&f, text).unwrap();
            assert_eq!(read(&f), None, "{text:?}");
            assert_eq!(try_in(&f, "1234", 0), Try::Wrong, "{text:?}");
        }
    }
}

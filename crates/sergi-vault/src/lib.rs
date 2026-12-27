//! Sergi's encrypted files. Each photo or video is one file of its own, holding all that is needed to put it back
//! (there is no index to lose):
//!
//! ```text
//! "PLYGVLT1" | id (16) | meta length (u32 LE) | thumbnail length (u32 LE)
//! sealed head: SHA-256 of the content (32) | its size (u64 LE) | the meta text
//! sealed thumbnail (a JPEG)
//! the content in sealed pieces of 64 KiB
//! ```
//!
//! Sealed: ChaCha20-Poly1305 (16 bytes longer), with a key of the file's own (SHA-256 of the master key and the id),
//! each part with its own nonce. The content is read at any place by opening only the pieces there.
//!
//! A file is written as `.part`, read back and compared, then named `.pending` (the original is still there), and
//! `.bin` once the original is gone. Nothing here deletes an original.

mod code;
mod wrap;

pub use code::{new_code, normal_code, open_with_code, seal_with_code};
pub use wrap::{open_with_key, seal_with_key};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, ZeroizeOnDrop};

const MAGIC: &[u8; 8] = b"PLYGVLT1";
const PREFIX: u64 = 8 + 16 + 4 + 4;
const PIECE: usize = 64 * 1024;
const TAG: usize = 16;
/// The head before the meta text.
const HEAD: usize = 32 + 8;
/// No meta or thumbnail is near this: a longer one is a broken file.
const MAX_PART: u32 = 16 << 20;

/// The master key, or a key made from it. Never Copy: every copy is a clone made on purpose, and each one is wiped
/// from memory when it is dropped. Its bytes are never shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Key([u8; 32]);

impl Key {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl From<[u8; 32]> for Key {
    fn from(b: [u8; 32]) -> Key {
        Key(b)
    }
}

/// The bytes are taken whatever the length was; a wrong length gives them back.
impl TryFrom<Vec<u8>> for Key {
    type Error = Vec<u8>;

    fn try_from(mut v: Vec<u8>) -> Result<Key, Vec<u8>> {
        let key = <[u8; 32]>::try_from(v.as_slice()).map(Key);
        match key {
            Ok(key) => {
                v.zeroize();
                Ok(key)
            }
            Err(_) => Err(v),
        }
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(hidden)")
    }
}

impl Zeroize for Key {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl ZeroizeOnDrop for Key {}

/// A new random key.
pub fn new_key() -> io::Result<Key> {
    let mut k = Key([0; 32]);
    getrandom::fill(&mut k.0).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(k)
}

#[derive(Clone, Copy)]
enum Part {
    Head = 1,
    Thumb = 2,
    Content = 3,
}

pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(b)
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

fn nonce(part: Part, n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[0] = part as u8;
    b[4..].copy_from_slice(&n.to_le_bytes());
    b.into()
}

/// (the cipher wipes its own copy of the key when dropped)
pub(crate) fn cipher(key: &Key) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(key.as_bytes().into())
}

fn file_cipher(master: &Key, id: &[u8; 16]) -> ChaCha20Poly1305 {
    // (the label is part of the format since the first version: encrypted files need it as it is)
    let mut h = Sha256::new().chain_update(b"gallery file").chain_update(master.as_bytes()).chain_update(id).finalize();
    let key = Key(h.into());
    h.zeroize();
    cipher(&key)
}

fn seal(c: &ChaCha20Poly1305, part: Part, n: u64, data: &[u8]) -> io::Result<Vec<u8>> {
    c.encrypt(&nonce(part, n), data).map_err(|_| broken("couldn't seal"))
}

fn unseal(c: &ChaCha20Poly1305, part: Part, n: u64, data: &[u8]) -> io::Result<Vec<u8>> {
    c.decrypt(&nonce(part, n), data).map_err(|_| broken("not this key's, or changed"))
}

/// Fills `buf` as far as the source goes.
fn fill(src: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match src.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// The SHA-256 of all that `src` gives.
pub fn sha_of(src: &mut impl Read) -> io::Result<[u8; 32]> {
    let mut h = Sha256::new();
    let mut buf = vec![0; PIECE];
    loop {
        let n = fill(src, &mut buf)?;
        h.update(&buf[..n]);
        if n < buf.len() {
            return Ok(h.finalize().into());
        }
    }
}

/// A folder of sealed files under one key.
#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    key: Key,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub file: PathBuf,
    pub meta: String,
    pub size: u64,
    pub sha: [u8; 32],
    /// Its original may still be there.
    pub pending: bool,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>, key: impl Into<Key>) -> Store {
        Store { dir: dir.into(), key: key.into() }
    }

    /// Seals all of `src` into a new file (pending), read back and compared before it counts; nothing is left of a
    /// try that fails.
    pub fn add(&self, meta: &str, thumb: &[u8], src: &mut impl Read) -> io::Result<Entry> {
        std::fs::create_dir_all(&self.dir)?;
        let id: [u8; 16] = random()?;
        let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let part = self.dir.join(format!("{name}.part"));
        let added = self.write(&part, &id, meta, thumb, src).and_then(|sha| {
            let r = Reader::open(&part, &self.key)?;
            if r.sha != sha || r.hash()? != sha || r.meta != meta || r.thumb()? != thumb {
                return Err(broken("written wrong"));
            }
            let file = self.dir.join(format!("{name}.pending"));
            std::fs::rename(&part, &file)?;
            sync_dir(&self.dir);
            Ok(Entry { file, meta: meta.to_string(), size: r.size, sha, pending: true })
        });
        if added.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        added
    }

    fn write(&self, part: &Path, id: &[u8; 16], meta: &str, thumb: &[u8], src: &mut impl Read) -> io::Result<[u8; 32]> {
        let c = file_cipher(&self.key, id);
        let mut out = File::create_new(part)?;
        out.write_all(MAGIC)?;
        out.write_all(id)?;
        out.write_all(&(meta.len() as u32).to_le_bytes())?;
        out.write_all(&(thumb.len() as u32).to_le_bytes())?;
        // (the head's room: its hash and size are known at the end)
        out.write_all(&vec![0; HEAD + meta.len() + TAG])?;
        out.write_all(&seal(&c, Part::Thumb, 0, thumb)?)?;
        let (mut hash, mut size, mut buf) = (Sha256::new(), 0u64, vec![0; PIECE]);
        for n in 0.. {
            let got = fill(src, &mut buf)?;
            if got > 0 {
                hash.update(&buf[..got]);
                size += got as u64;
                out.write_all(&seal(&c, Part::Content, n, &buf[..got])?)?;
            }
            if got < PIECE {
                break;
            }
        }
        let sha: [u8; 32] = hash.finalize().into();
        let mut head = sha.to_vec();
        head.extend(size.to_le_bytes());
        head.extend(meta.as_bytes());
        out.seek(SeekFrom::Start(PREFIX))?;
        out.write_all(&seal(&c, Part::Head, 0, &head)?)?;
        out.sync_all()?;
        Ok(sha)
    }

    /// The files whose heads open with the key, and how many don't.
    pub fn list(&self) -> (Vec<Entry>, usize) {
        let (mut out, mut unreadable) = (Vec::new(), 0);
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let file = e.path();
            let pending = match file.extension().and_then(|x| x.to_str()) {
                Some("pending") => true,
                Some("bin") => false,
                _ => continue,
            };
            match Reader::open(&file, &self.key) {
                Ok(r) => out.push(Entry { file, meta: r.meta.clone(), size: r.size, sha: r.sha, pending }),
                Err(_) => unreadable += 1,
            }
        }
        out.sort_by(|a, b| a.file.cmp(&b.file));
        (out, unreadable)
    }

    pub fn open(&self, file: &Path) -> io::Result<Reader> {
        Reader::open(file, &self.key)
    }

    /// What a killed run left half written (its original is untouched). Only while nothing is being added.
    pub fn clean(&self) {
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Whether a folder holds any sealed file (pending or not), whatever its key.
pub fn holds_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "bin" || x == "pending"))
}

/// A pending file's original is gone: it counts for itself from now on.
pub fn finish(file: &Path) -> io::Result<PathBuf> {
    let to = file.with_extension("bin");
    std::fs::rename(file, &to)?;
    Ok(to)
}

fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

/// A sealed file opened.
pub struct Reader {
    file: File,
    cipher: ChaCha20Poly1305,
    pub meta: String,
    pub size: u64,
    pub sha: [u8; 32],
    thumb_len: usize,
    thumb_at: u64,
    content_at: u64,
    /// The piece read last (a player asks for a few KB at a time).
    last: RefCell<Option<(u64, Vec<u8>)>>,
}

impl Reader {
    fn open(path: &Path, key: &Key) -> io::Result<Reader> {
        let mut file = File::open(path)?;
        let mut p = [0u8; PREFIX as usize];
        file.read_exact(&mut p)?;
        if &p[..8] != MAGIC {
            return Err(broken("not a sealed file"));
        }
        let id: [u8; 16] = p[8..24].try_into().expect("16 bytes");
        let number = |at: usize| u32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"));
        let (meta_len, thumb_len) = (number(24), number(28));
        if meta_len > MAX_PART || thumb_len > MAX_PART {
            return Err(broken("lengths"));
        }
        let cipher = file_cipher(key, &id);
        let mut head = vec![0; HEAD + meta_len as usize + TAG];
        file.read_exact(&mut head)?;
        let head = unseal(&cipher, Part::Head, 0, &head)?;
        let thumb_at = PREFIX + (HEAD + meta_len as usize + TAG) as u64;
        Ok(Reader {
            sha: head[..32].try_into().expect("32 bytes"),
            size: u64::from_le_bytes(head[32..40].try_into().expect("8 bytes")),
            meta: String::from_utf8(head[HEAD..].to_vec()).map_err(|_| broken("meta"))?,
            thumb_len: thumb_len as usize,
            thumb_at,
            content_at: thumb_at + thumb_len as u64 + TAG as u64,
            file,
            cipher,
            last: RefCell::new(None),
        })
    }

    pub fn thumb(&self) -> io::Result<Vec<u8>> {
        let mut b = vec![0; self.thumb_len + TAG];
        let mut f = &self.file;
        f.seek(SeekFrom::Start(self.thumb_at))?;
        f.read_exact(&mut b)?;
        unseal(&self.cipher, Part::Thumb, 0, &b)
    }

    /// The content's `n`th piece; none past its end.
    fn piece(&self, n: u64) -> io::Result<Option<Vec<u8>>> {
        let start = n * PIECE as u64;
        if start >= self.size {
            return Ok(None);
        }
        let mut b = vec![0; (self.size - start).min(PIECE as u64) as usize + TAG];
        let mut f = &self.file;
        f.seek(SeekFrom::Start(self.content_at + n * (PIECE + TAG) as u64))?;
        f.read_exact(&mut b)?;
        unseal(&self.cipher, Part::Content, n, &b).map(Some)
    }

    /// Up to `len` bytes of the content from `at` (fewer at its end). One caller at a time.
    pub fn read_at(&self, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let end = at.saturating_add(len as u64).min(self.size);
        let mut out = Vec::with_capacity(end.saturating_sub(at) as usize);
        let mut pos = at;
        while pos < end {
            let n = pos / PIECE as u64;
            let mut last = self.last.borrow_mut();
            if last.as_ref().is_none_or(|(k, _)| *k != n) {
                *last = self.piece(n)?.map(|p| (n, p));
            }
            let Some((_, piece)) = last.as_ref() else { break };
            let from = (pos % PIECE as u64) as usize;
            let to = piece.len().min(from + (end - pos) as usize);
            out.extend_from_slice(&piece[from..to]);
            pos += (to - from) as u64;
        }
        Ok(out)
    }

    pub fn copy_to(&self, out: &mut impl Write) -> io::Result<()> {
        let mut n = 0;
        while let Some(p) = self.piece(n)? {
            out.write_all(&p)?;
            n += 1;
        }
        Ok(())
    }

    /// The SHA-256 of the content as it opens now.
    pub fn hash(&self) -> io::Result<[u8; 32]> {
        let mut h = Sha256::new();
        self.copy_to(&mut h)?;
        Ok(h.finalize().into())
    }
}

//! The recovery code: 25 letters and digits (125 random bits) that open the master key when the phone's own key store
//! can't. It is shown once and kept nowhere.

use crate::{Key, cipher, random};
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::Aead;
use sha2::{Digest, Sha256};
use std::io;
use zeroize::Zeroize;

/// Crockford's base 32: no I, L, O or U to misread.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LENGTH: usize = 25;
const ROUNDS: u32 = 100_000;

/// A new code, in groups of five: "7K2QD-…".
pub fn new_code() -> io::Result<String> {
    let bytes: [u8; LENGTH] = random()?;
    let letters: Vec<char> = bytes.iter().map(|b| LETTERS[(b % 32) as usize] as char).collect();
    Ok(letters.chunks(5).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join("-"))
}

/// A typed code as it was made: any case, spaces or dashes, O for 0, I or L for 1. None if it can't be one.
pub fn normal_code(typed: &str) -> Option<String> {
    let code: Option<String> = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| {
            let c = match c {
                'ı' | 'İ' => '1',
                c => c.to_ascii_uppercase(),
            };
            let c = match c {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            LETTERS.contains(&u8::try_from(c).ok()?).then_some(c)
        })
        .collect();
    code.filter(|c| c.len() == LENGTH)
}

fn key_of(code: &str, salt: &[u8]) -> Key {
    // (the label is part of the format since the first version: encrypted files need it as it is)
    let mut h = Sha256::new().chain_update(b"gallery code").chain_update(salt).chain_update(code).finalize();
    for _ in 0..ROUNDS {
        h = Sha256::new().chain_update(h).chain_update(salt).finalize();
    }
    let key = Key::from(<[u8; 32]>::from(h));
    h.zeroize();
    key
}

/// The master key sealed with a code: a salt, then the key. None if `code` isn't one.
pub fn seal_with_code(key: &Key, code: &str) -> Option<Vec<u8>> {
    let salt: [u8; 16] = random().ok()?;
    // (a salt makes a key of its own: the nonce is used once)
    let sealed = cipher(&key_of(&normal_code(code)?, &salt)).encrypt(&Nonce::default(), key.as_bytes().as_slice()).ok()?;
    Some([salt.as_slice(), &sealed].concat())
}

/// The master key, if `code` is the one it was sealed with (what was opened is wiped either way).
pub fn open_with_code(sealed: &[u8], code: &str) -> Option<Key> {
    let (salt, sealed) = sealed.split_at_checked(16)?;
    let opened = cipher(&key_of(&normal_code(code)?, salt)).decrypt(&Nonce::default(), sealed).ok()?;
    Key::try_from(opened).map_err(|mut v| v.zeroize()).ok()
}

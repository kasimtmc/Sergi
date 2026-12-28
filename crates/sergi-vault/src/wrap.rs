//! The master key sealed with another key that a system store keeps (Linux's keyring): a random nonce, then the key.
//! The keeping key is used for every seal, so each one takes a nonce of its own.

use crate::{Key, cipher, random};
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::Aead;
use zeroize::Zeroize;

/// `key` sealed with `keeping`. None if the system gave no random numbers.
pub fn seal_with_key(key: &Key, keeping: &Key) -> Option<Vec<u8>> {
    let nonce: [u8; 12] = random().ok()?;
    let sealed = cipher(keeping).encrypt(Nonce::from_slice(&nonce), key.as_bytes().as_slice()).ok()?;
    Some([nonce.as_slice(), &sealed].concat())
}

/// The key sealed with `keeping`, if it was (what was opened is wiped either way).
pub fn open_with_key(sealed: &[u8], keeping: &Key) -> Option<Key> {
    let (nonce, sealed) = sealed.split_at_checked(12)?;
    let opened = cipher(keeping).decrypt(Nonce::from_slice(nonce), sealed).ok()?;
    Key::try_from(opened).map_err(|mut v| v.zeroize()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::new_key;

    #[test]
    fn a_key_sealed_with_another_opens_with_it_only() {
        let (key, keeping, other) = (new_key().unwrap(), new_key().unwrap(), new_key().unwrap());
        let sealed = seal_with_key(&key, &keeping).unwrap();
        assert_eq!(open_with_key(&sealed, &keeping).as_ref(), Some(&key));
        assert_eq!(open_with_key(&sealed, &other), None);
    }

    #[test]
    fn each_seal_is_new_and_a_changed_one_doesnt_open() {
        let (key, keeping) = (new_key().unwrap(), new_key().unwrap());
        let (a, b) = (seal_with_key(&key, &keeping).unwrap(), seal_with_key(&key, &keeping).unwrap());
        assert_ne!(a, b, "a nonce of its own each time");
        for i in 0..a.len() {
            let mut changed = a.clone();
            changed[i] ^= 1;
            assert_eq!(open_with_key(&changed, &keeping), None, "byte {i}");
        }
        for n in 0..a.len() {
            assert_eq!(open_with_key(&a[..n], &keeping), None, "cut at {n}");
        }
    }
}

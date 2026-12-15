use gallery_vault::{Key, Store};
use zeroize::{Zeroize, ZeroizeOnDrop};

fn wiped_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn a_key_is_wiped_when_dropped_and_so_is_every_copy() {
    // (no Copy: a copy is a clone, and each clone wipes itself)
    wiped_on_drop::<Key>();
    let mut k = Key::from([7; 32]);
    let copy = k.clone();
    k.zeroize();
    assert_eq!(k.as_bytes(), &[0; 32]);
    assert_eq!(copy.as_bytes(), &[7; 32]);
}

#[test]
fn a_key_never_shows_its_bytes() {
    let shown = format!("{:?}", Key::from([171; 32]));
    assert!(!shown.contains("171") && !shown.to_lowercase().contains("ab"), "{shown}");
}

#[test]
fn a_key_is_taken_only_from_thirty_two_bytes() {
    assert_eq!(Key::try_from(vec![5u8; 32]).ok(), Some(Key::from([5; 32])));
    assert!(Key::try_from(vec![5u8; 31]).is_err() && Key::try_from(vec![5u8; 33]).is_err());
}

#[test]
fn a_store_takes_a_key_or_its_bytes() {
    let d = std::env::temp_dir().join(format!("gallery-vault-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let a = Store::new(&d, Key::from([3; 32]));
    let e = a.add("m", b"", &mut &b"abc"[..]).unwrap();
    assert_eq!(Store::new(&d, [3; 32]).open(&e.file).unwrap().size, 3);
    let _ = std::fs::remove_dir_all(&d);
}

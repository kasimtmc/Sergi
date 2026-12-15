use gallery_vault::*;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gallery-vault-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn content(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 % 251) as u8).collect()
}

#[test]
fn what_goes_in_comes_out_whatever_its_length() {
    let s = Store::new(dir("round"), [7; 32]);
    for len in [0, 1, 65_535, 65_536, 65_537, 131_072, 300_000] {
        let data = content(len);
        let e = s.add("meta ığüşöç", b"thumb", &mut data.as_slice()).unwrap();
        assert!(e.pending && e.size == len as u64 && e.sha == sha_of(&mut data.as_slice()).unwrap());
        let r = s.open(&e.file).unwrap();
        let mut back = Vec::new();
        r.copy_to(&mut back).unwrap();
        assert_eq!(back, data, "{len}");
        assert_eq!((r.meta.as_str(), r.thumb().unwrap().as_slice()), ("meta ığüşöç", b"thumb".as_slice()));
    }
    assert_eq!(s.list().0.len(), 7);
}

#[test]
fn any_place_is_read() {
    let s = Store::new(dir("places"), [7; 32]);
    let data = content(200_000);
    let e = s.add("", b"", &mut data.as_slice()).unwrap();
    let r = s.open(&e.file).unwrap();
    for (at, len) in [(0, 10), (65_530, 12), (60_000, 140_000), (199_990, 100), (200_000, 5), (900_000, 5), (3, 0)] {
        let want = &data[at.min(data.len())..(at + len).min(data.len())];
        assert_eq!(r.read_at(at as u64, len).unwrap(), want, "{at} {len}");
    }
}

#[test]
fn nothing_readable_is_on_the_disk() {
    let s = Store::new(dir("hidden"), [7; 32]);
    let e = s.add("IMG_secret.jpg", b"THUMBNAIL", &mut b"THE PHOTO ITSELF".as_slice()).unwrap();
    let raw = std::fs::read(&e.file).unwrap();
    for text in ["IMG_secret", "THUMBNAIL", "THE PHOTO"] {
        assert!(!raw.windows(text.len()).any(|w| w == text.as_bytes()), "{text}");
    }
}

#[test]
fn another_key_or_a_changed_byte_does_not_open() {
    let d = dir("changed");
    let s = Store::new(&d, [7; 32]);
    let e = s.add("m", b"t", &mut content(100_000).as_slice()).unwrap();
    assert_eq!(Store::new(&d, [8; 32]).list(), (Vec::new(), 1));
    let mut raw = std::fs::read(&e.file).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 1;
    std::fs::write(&e.file, &raw).unwrap();
    assert!(s.open(&e.file).unwrap().hash().is_err());
    // cut short
    std::fs::write(&e.file, &raw[..70_000]).unwrap();
    assert!(s.open(&e.file).unwrap().hash().is_err());
}

#[test]
fn a_source_that_fails_leaves_nothing() {
    struct Fails(usize);
    impl std::io::Read for Fails {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                return Err(std::io::Error::other("gone"));
            }
            self.0 -= 1;
            Ok(b.len())
        }
    }
    let d = dir("fails");
    assert!(Store::new(&d, [7; 32]).add("m", b"", &mut Fails(3)).is_err());
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    assert!(!holds_files(&d));
}

#[test]
fn finished_files_are_no_longer_pending() {
    let d = dir("finish");
    let s = Store::new(&d, [7; 32]);
    let e = s.add("m", b"", &mut b"x".as_slice()).unwrap();
    assert!(holds_files(&d) && s.list().0[0].pending);
    finish(&e.file).unwrap();
    assert!(holds_files(&d) && !s.list().0[0].pending);
}

#[test]
fn the_code_opens_the_key_however_it_is_typed() {
    let (key, code) = (Key::from([9u8; 32]), new_code().unwrap());
    assert_eq!(code.len(), 29);
    let sealed = seal_with_code(&key, &code).unwrap();
    assert_eq!(open_with_code(&sealed, &code), Some(key.clone()));
    assert_eq!(open_with_code(&sealed, &code.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l")), Some(key));
    assert_eq!(open_with_code(&sealed, &new_code().unwrap()), None);
    assert_eq!(open_with_code(&sealed, "short"), None);
    assert_eq!(open_with_code(b"", &code), None);
}

/// Opened and read whole; Err anywhere along the way is what a broken file must give (never a panic, never data).
fn read_whole(s: &Store, file: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let r = s.open(file)?;
    r.thumb()?;
    r.hash()?;
    let mut out = Vec::new();
    r.copy_to(&mut out)?;
    Ok(out)
}

#[test]
fn no_broken_file_opens() {
    let d = dir("broken");
    let s = Store::new(&d, [7; 32]);
    let data = content(70_000);
    let e = s.add("meta", b"thumb", &mut data.as_slice()).unwrap();
    let raw = std::fs::read(&e.file).unwrap();
    assert_eq!(read_whole(&s, &e.file).unwrap(), data);
    let probe = d.join("probe.bin");
    // empty, and cut short at many lengths
    for len in (0..raw.len()).step_by(97).chain([0, 1, 7, 8, 31, 32, 33, raw.len() - 1]) {
        std::fs::write(&probe, &raw[..len]).unwrap();
        assert!(read_whole(&s, &probe).is_err(), "cut at {len}");
    }
    // one bit changed at every place of the start (the prefix, head and thumbnail) and here and there after
    for at in (0..200).chain((200..raw.len()).step_by(1009)) {
        let mut b = raw.clone();
        b[at] ^= 0x10;
        std::fs::write(&probe, &b).unwrap();
        assert!(read_whole(&s, &probe).is_err(), "changed at {at}");
    }
    // lengths in the prefix far too long
    for at in [24, 28] {
        let mut b = raw.clone();
        b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&probe, &b).unwrap();
        assert!(read_whole(&s, &probe).is_err(), "length at {at}");
    }
    // something else entirely
    std::fs::write(&probe, b"PLYGVLT1 but nothing after").unwrap();
    assert!(read_whole(&s, &probe).is_err());
    let _ = std::fs::remove_file(&probe);
    assert_eq!(s.list().0.len(), 1);
}

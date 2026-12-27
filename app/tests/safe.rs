//! The hidden albums' files encrypted and put back, on the desktop's development side: one test, since the app's state
//! is one for the process.

use sergi::platform::bridge;
use sergi::{safe, vault};
use sergi_index::MediaItem;
use kompoz::secrets::{MemorySecretBackend, set_secret_backend};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A GIF of one white pixel.
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn finished() -> safe::Report {
    until("the job ends", || safe::state().job.is_none() && safe::state().report.is_some());
    safe::state().report.unwrap()
}

fn files(dir: &Path, ext: &str) -> usize {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == ext)).count()
}

#[test]
fn files_go_in_and_come_back_the_same() {
    // ($SERGI_TEST_DIR: kept, to look at it in the app)
    let keep = std::env::var_os("SERGI_TEST_DIR");
    let root = keep.clone().map_or_else(|| std::env::temp_dir().join(format!("sergi-safe-{}", std::process::id())), Into::into);
    let (pics, home) = (root.join("pics"), root.join("home"));
    let album = pics.join("Gizli");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: the only test of this process, before any other thread reads them.
    unsafe {
        std::env::set_var("SERGI_DIR", &pics);
        std::env::set_var("HOME", &home);
        std::env::set_var("TMPDIR", &home);
    }
    let icon = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/icon-256.png")).unwrap();
    let video: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 253) as u8).collect();
    let put = || {
        std::fs::write(album.join("bir.png"), &icon).unwrap();
        std::fs::write(album.join("iki.mp4"), &video).unwrap();
        // a photo by its name only: it couldn't be shown from memory
        std::fs::write(album.join("değil.jpg"), b"not a photo at all").unwrap();
        std::fs::write(album.join("hareketli.gif"), GIF).unwrap();
    };
    put();
    // (the system's keyring, as the platform sets it as it starts: a test's own)
    let keyring = Arc::new(MemorySecretBackend::new().with_default_service("com.plyg.sergi"));
    set_secret_backend(Some(keyring.clone()));
    let vault_dir = bridge().vault_dir().unwrap();
    let all = || -> Vec<MediaItem> { bridge().query_media(true) };
    let sealed = |name: &str| safe::state().items.iter().find(|i| i.path.ends_with(name)).cloned().unwrap();

    vault::enter();
    let code = sergi_vault::new_code().unwrap();
    assert!(!safe::state().on && safe::turn_on(&code) && safe::state().on);
    assert!(!safe::turn_on(&code), "never over a key in use");
    assert_eq!(keyring.len(), 1, "the key the master key is sealed with, in the keyring");
    assert!(std::fs::read_to_string(vault_dir.join("key.txt")).unwrap().lines().any(|l| l.starts_with("phone 6b657972696e6731")),
        "sealed through the keyring");

    // in: the photos and the video, not what isn't a photo
    assert!(safe::seal(all()));
    let r = finished();
    assert_eq!((r.done, r.left, r.why), (3, 1, None));
    assert!(!album.join("bir.png").exists() && !album.join("iki.mp4").exists() && !album.join("hareketli.gif").exists());
    assert!(album.join("değil.jpg").exists());
    assert_eq!((files(&vault_dir, "bin"), files(&vault_dir, "pending"), files(&vault_dir, "part")), (3, 0, 0));
    assert_eq!(safe::content(&sealed("bir.png")).unwrap(), icon);
    assert_eq!(safe::content(&sealed("hareketli.gif")).unwrap(), GIF);
    assert!(safe::thumb(&sealed("bir.png")).is_some());
    if keep.is_some() {
        println!("{code}");
        return;
    }

    // closed: nothing in memory; open again: there
    vault::leave();
    assert!(safe::state().items.is_empty());
    vault::enter();
    until("listed again", || safe::state().items.len() == 3);

    // cut off before the originals were deleted: the copies go, the originals stay
    let one = sealed("bir.png");
    let stem = one.path.trim_start_matches("vault:").split('/').next().unwrap().to_string();
    vault::leave();
    std::fs::rename(vault_dir.join(format!("{stem}.bin")), vault_dir.join(format!("{stem}.pending"))).unwrap();
    std::fs::write(album.join("bir.png"), &icon).unwrap();
    vault::enter();
    until("the copy is dropped", || safe::state().items.len() == 2);
    assert_eq!(std::fs::read(album.join("bir.png")).unwrap(), icon);

    // cut off after they were deleted: the copy is the file
    let video_item = sealed("iki.mp4");
    let stem = video_item.path.trim_start_matches("vault:").split('/').next().unwrap().to_string();
    vault::leave();
    std::fs::rename(vault_dir.join(format!("{stem}.bin")), vault_dir.join(format!("{stem}.pending"))).unwrap();
    vault::enter();
    until("the copy is kept", || files(&vault_dir, "bin") == 2 && safe::state().items.len() == 2);

    // the phone lost its key: the code brings it back
    vault::leave();
    let keys = std::fs::read_to_string(vault_dir.join("key.txt")).unwrap();
    std::fs::write(vault_dir.join("key.txt"), keys.lines().find(|l| l.starts_with("code")).unwrap()).unwrap();
    vault::enter();
    until("the code is asked for", || safe::state().needs_code);
    assert!(!safe::turn_off() && !safe::recover(&sergi_vault::new_code().unwrap()) && safe::is_code(&code) && safe::recover(&code));
    until("listed with the code", || safe::state().items.len() == 2 && safe::state().job.is_none());

    // out: the same bytes, and nothing left behind
    until("free", safe::turn_off);
    let r = finished();
    assert_eq!((r.done, r.left, r.why), (2, 0, None));
    assert_eq!(std::fs::read(album.join("iki.mp4")).unwrap(), video);
    assert_eq!(std::fs::read(album.join("hareketli.gif")).unwrap(), GIF);
    assert!(!safe::state().on && safe::state().items.is_empty() && !sergi_vault::holds_files(&vault_dir));
    let _ = std::fs::remove_dir_all(&root);
}

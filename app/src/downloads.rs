//! The AI models' downloads (Plan 5c): a feature's missing files from plyGround's model repository, each written to
//! a `.part` file (going on from it after an interruption), its size and SHA-256 checked, then put in place. One
//! feature at a time per worker; the UI follows a state of all of them.

use crate::platform::bridge;
use sergi_ai::{Feature, Model, Models};
use kompoz::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where the models come from (Kasim's Hugging Face repository).
const BASE: &str = "https://huggingface.co/kasimtmc/plyg-models/resolve/main/";

/// A feature's download as the UI shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Download {
    Running { done: u64, total: u64 },
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Downloads {
    pub jobs: HashMap<Feature, Download>,
    /// Counts each change to the models on the device (a download done, a feature deleted): what shows tools by
    /// their models reads it, so it is drawn again.
    pub version: u64,
}

fn state() -> &'static MutableState<Downloads> {
    static STATE: OnceLock<MutableState<Downloads>> = OnceLock::new();
    STATE.get_or_init(|| mutable_state_of(Downloads::default()))
}

/// The downloads now (a state: the UI follows it).
pub fn downloads() -> Downloads {
    state().get()
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

fn change(f: impl FnOnce(&mut Downloads)) {
    let s = state();
    let mut d = s.get();
    f(&mut d);
    s.set(d);
}

/// Starts downloading `feature`'s missing models (nothing if it is already running).
pub fn start(feature: Feature) {
    if matches!(downloads().jobs.get(&feature), Some(Download::Running { .. })) {
        return;
    }
    let total = feature.size();
    change(|d| {
        d.jobs.insert(feature, Download::Running { done: 0, total });
    });
    std::thread::Builder::new()
        .name("sergi-model-download".into())
        .spawn(move || {
            let result = download_feature(feature);
            change(|d| {
                match result {
                    Ok(()) => {
                        d.jobs.remove(&feature);
                    }
                    Err(e) => {
                        d.jobs.insert(feature, Download::Failed(e));
                    }
                }
                d.version += 1;
            });
        })
        .expect("model download worker");
}

fn download_feature(feature: Feature) -> Result<(), String> {
    let models = models();
    let _ = std::fs::create_dir_all(models.dir());
    // what is already here counts as done
    let mut before: u64 = feature.models().iter().filter(|m| models.present(**m)).map(|m| m.size()).sum();
    for &m in feature.models() {
        if models.present(m) {
            continue;
        }
        let path = models.path(m);
        let part = part_path(&path);
        // the progress: the part file's size, read while the download runs
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watch = {
            let (part, stop) = (part.clone(), stop.clone());
            let total = feature.size();
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let now = std::fs::metadata(&part).map_or(0, |md| md.len());
                    change(|d| {
                        d.jobs.insert(feature, Download::Running { done: before + now, total });
                    });
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            })
        };
        let ok = bridge().download(&format!("{BASE}{}", m.file()), &part);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = watch.join();
        if !ok {
            return Err("download_failed".into());
        }
        if let Err(e) = verify(&part, m) {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
        before += m.size();
    }
    Ok(())
}

fn part_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    PathBuf::from(p)
}

/// The file is the model: its size, its SHA-256.
fn verify(file: &Path, m: Model) -> Result<(), String> {
    let len = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if len != m.size() {
        return Err("download_corrupt".into());
    }
    if sha256(file).map_err(|e| e.to_string())? != m.sha256() {
        return Err("download_corrupt".into());
    }
    Ok(())
}

fn sha256(file: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(file)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Removes `feature`'s models from the device (their sessions forgotten first).
pub fn delete(feature: Feature) {
    let models = models();
    // (a model another feature has whole stays: the face finder is the face restorer's and beautifying's)
    let shared: Vec<sergi_ai::Model> = Feature::ALL
        .iter()
        .filter(|f| **f != feature && models.has(**f))
        .flat_map(|f| f.models().iter().copied())
        .collect();
    for &m in feature.models() {
        if shared.contains(&m) {
            continue;
        }
        models.forget(m);
        let path = models.path(m);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(part_path(&path));
    }
    change(|d| {
        d.jobs.remove(&feature);
        d.version += 1;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_a_file() {
        let dir = std::env::temp_dir().join(format!("sergi-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(sha256(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_rejects_wrong_size_or_hash() {
        let dir = std::env::temp_dir().join(format!("sergi-verify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, b"not a model").unwrap();
        assert!(verify(&f, Model::FaceDetect).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

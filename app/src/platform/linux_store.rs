//! What Sergi keeps of the library itself on Linux, where Android's MediaStore keeps it: the favourites, by path
//! (`favorites.txt` in the app's data, one path a line).

use std::collections::HashSet;
use std::path::Path;

const FILE: &str = "favorites.txt";

/// The favourites' paths kept in `dir`.
pub fn favorites(dir: &Path) -> HashSet<String> {
    std::fs::read_to_string(dir.join(FILE)).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// `paths` made favourites (`on`) or not, kept in `dir`.
pub fn set(dir: &Path, paths: &[String], on: bool) {
    let mut all = favorites(dir);
    for p in paths {
        if on {
            all.insert(p.clone());
        } else {
            all.remove(p);
        }
    }
    let mut lines: Vec<&String> = all.iter().collect();
    lines.sort();
    let _ = std::fs::create_dir_all(dir);
    let text: String = lines.iter().map(|p| format!("{p}\n")).collect();
    let _ = std::fs::write(dir.join(FILE), text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favourites_round_trip() {
        let dir = std::env::temp_dir().join(format!("gallery-favs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        set(&dir, &["/p/a.jpg".into(), "/p/b.jpg".into()], true);
        set(&dir, &["/p/a.jpg".into()], false);
        assert_eq!(favorites(&dir), HashSet::from(["/p/b.jpg".to_string()]));
        // kept: read again from the disk
        assert!(dir.join(FILE).exists());
        assert!(favorites(&dir.join("none")).is_empty());
    }
}

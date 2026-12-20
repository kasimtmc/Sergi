//! What the user reads names the file app by its name, Konrul (AirLink until 0.5.6); its ids (package, permission,
//! provider, socket, the Download/AirLink folder) keep the old name and aren't text the user reads.

use std::path::Path;

fn shown(file: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap()
}

#[test]
fn the_file_app_is_konrul_in_every_language() {
    for file in ["kompozResources/values/strings.xml", "kompozResources/values-tr/strings.xml"] {
        let text = shown(file);
        let old: Vec<&str> = text.lines().filter(|l| l.contains("AirLink")).collect();
        assert!(old.is_empty(), "{file}: {old:#?}");
        assert!(text.contains("Konrul"), "{file}");
    }
}

#[test]
fn the_readmes_link_konrul() {
    for file in ["../README.md", "../README.tr.md"] {
        let text = shown(file);
        assert!(!text.contains("AirLink"), "{file}");
        assert!(text.contains("[Konrul](https://github.com/kasimtmc/Konrul)"), "{file}");
    }
}

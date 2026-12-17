//! What the libmpv built for Android (scripts/build-libmpv-android.sh) may hold. The .so files aren't in git: with
//! none built, there is nothing to check.

use std::path::PathBuf;

fn libavcodec() -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../android/app/libs/arm64-v8a/libavcodec.so");
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(_) => {
            eprintln!("no {} built: nothing to check", path.display());
            None
        }
    }
}

/// Whether the library's symbol table names `symbol` (the build isn't stripped).
fn has_symbol(lib: &[u8], symbol: &str) -> bool {
    let wanted = format!("\0{symbol}\0");
    lib.windows(wanted.len()).any(|w| w == wanted.as_bytes())
}

/// HEVC is decoded only by the phone (MediaCodec: its hardware, or Android's own decoder), never by a decoder of
/// Sergi's own.
#[test]
fn no_software_hevc_decoder_and_the_phones_one_kept() {
    let Some(lib) = libavcodec() else { return };
    assert!(!has_symbol(&lib, "ff_hevc_decoder"), "FFmpeg's own HEVC decoder is in libavcodec.so");
    assert!(has_symbol(&lib, "ff_hevc_mediacodec_decoder"), "the MediaCodec HEVC decoder is missing");
}

/// No VVC (H.266) decoder either: VVC is left to the phone too (FFmpeg has no MediaCodec one for it, so a VVC video
/// doesn't play in mpv).
#[test]
fn no_software_vvc_decoder() {
    let Some(lib) = libavcodec() else { return };
    assert!(!has_symbol(&lib, "ff_vvc_decoder"), "FFmpeg's own VVC decoder is in libavcodec.so");
}

/// No encoder but the screenshots' (mpv-android's build leaves the others out); none for HEVC.
#[test]
fn no_hevc_encoder() {
    let Some(lib) = libavcodec() else { return };
    for encoder in ["ff_libx265_encoder", "ff_hevc_mediacodec_encoder"] {
        assert!(!has_symbol(&lib, encoder), "{encoder} is in libavcodec.so");
    }
}

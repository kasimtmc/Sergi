# Measurements

What I measured, on my Xiaomi 14 Ultra unless it says otherwise, against the targets I set. If you change the grid,
the thumbnails or a model, measure again and update this page.

| What | Target | Measured | Where |
|---|---|---|---|
| Debug APK | — | 51.8 MB (libgallery.so 22.6 MB, dex 12.8 MB) | 2026-12-06, arm64 only |
| Debug APK, with mpv and ONNX Runtime | — | 111 MB of files, stored (libonnxruntime.so 36.3 MB, libgallery.so 28.6 MB, libavcodec.so 12.5 MB, dex 11.0 MB, libmpv.so 8.8 MB); the file 163 MB (Gradle's incremental packaging leaves gaps) | 2026-12-07, arm64 only, models not in it |
| First grid with 20 000 items | ≤ 1 s | ~0.3 s from the tap (Android's launch ~230 ms, then the grid at ~50–60 ms); before the kept library ~0.9 s | Xiaomi 14 Ultra, 2026-12-07, 20 000 test images + the phone's own |
| Frames over 8.3 ms while scrolling | < 1 % | 0 of 3190 (median 8.33 ms, worst 8.4 ms; 120 Hz) | Xiaomi 14 Ultra, 2026-12-07, ~27 s of scrolling and flinging |

## AI tools (desktop, 16 cores, ONNX Runtime CPU; 1600×1200 photo)

| Tool | First run (loads the model) | Next runs |
|---|---|---|
| Background removal (BiRefNet lite fp16) | 13.4 s | 10.4 s |
| Tap to select: encode once | 0.70 s | 0.71 s |
| Tap to select: each tap | 0.19 s | 0.06 s |
| Object removal (LaMa fp32, 512²) | 9.3 s | 2.5 s |

Background removal after the switch to BiRefNet lite 512 (fp32): 2.6 s next runs, peak 1.96 GB (the 1024 export:
10.4 s, peak 7.3 GB — MIUI killed Sergi past 6 GB). Peaks (4000×3000): tap to select 0.38 GB, object removal 1.0 GB.
ONNX Runtime's CPU arena and memory pattern are off: memory goes back after each run.

Object removal on big-lama (any size): the region scaled so the hole is ~200 px long in the model (its longer side
384–1024), the lost fine detail put back from around the hole. A toy car covering 40 % of a 1080×1922 picture:
1.0 s on the desktop (at 1024 it was 3.5 s and a grey haze); a small object 1.7 s; never run bigger than the region
(a small hole scaled up came out blotchy). On a plain ground the fill's tone is evened out with the ground's (a few
blurs at the model's size: no measurable cost). Worst case (a region at 1024):
7.6 s, peak 2.3 GB.

Enhance, colorize, styles and pencil on the desktop (16 cores): enhance 1080×1922 5.2 s, 3000×2000 15.4 s (half size, 256 px tiles);
colorize 2.0 s (512²); a style 0.9 s (longer side 1024); pencil 1.6 s. On the phone all four worked (2026-12-07).
Face restoration (desktop): 2 faces found in 30 ms, restored in 2.4 s (GFPGAN at 512 per face).

## 20 000 items (2026-12-07)

Measured with `app/src/perf.rs` (on when a file `perf` is in the app's cache folder: `adb shell run-as
com.plyg.sergi touch cache/perf`), 20 000 small JPEGs pushed to `Pictures/GalleryPerf` with dates over five
years (21 923 grid entries with the day headings), cold starts with `adb shell am start -W`:

- Reading the library from MediaStore: 610–750 ms (the system's cursor over 20 000 rows). The library is now kept
  (`cache/library.tsv`) and shown first: 25–35 ms; MediaStore's read replaces it a moment later (the grid stays,
  its scroll too).
- Grouping by day: ~4 ms.
- Scrolling: no late frame. The test images are small: the thumbnails are made on their own workers in any case.

Building: Gradle's cargo-ndk was killed (SIGTERM) compiling `sergi` while memory was tight (other builds, Gradle's
JVM); running the same `cargo ndk … rustc -p sergi --lib --crate-type cdylib --profile android` first, outside
Gradle, works, and Gradle then finds it built.

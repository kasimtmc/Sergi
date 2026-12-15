# Sergi

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

A gallery for project **𐰖𐰆𐰺𐱃 / Yurt**, written in Rust on [KompozR](https://github.com/kasimtmc/KompozR) (a
cross-platform application framework for Rust that brings Jetpack Compose's runtime and Material 3 to Rust, with its
own platform layers and GPU renderer). Android comes first; Linux and Windows will follow. It plays almost any video,
edits photos with tools that run on the device, and works together with [AirLink](https://github.com/kasimtmc/AirLink).

Türkçesi: [README.tr.md](README.tr.md).

## What it does

**Browsing**
- Photos by day and month in a pinch-to-zoom grid; albums (folders), favourites, videos, the trash; pinned albums.
- Memories: "on this day" and trips, found from where and when the photos were taken (places named on the device).
- Selection by long press and drag; share, favourite, delete, restore, send to a computer with AirLink.
- Search by what is in a photo or video, in words (an on-device image–text model).
- Opening photos and videos from other apps ("open with").
- A settings screen; the app in the system's colours (taken from the wallpaper), light, dark or as the system is.

**Video**
- A player built on libmpv: almost any container and codec, audio and subtitle tracks, speed, zoom, gestures
  (seek, volume, brightness), picture-in-picture.
- A video editor: trim and split on a timeline, speed and volume per part, adjustments and filters; export, Dolby
  Vision as HEVC.

**Photo editor**
- Crop, straighten, rotate, flip; adjustments (exposure, contrast, highlights, shadows, temperature, tint,
  saturation, sharpness, vignette) and filters; undo and redo; save as a copy or over the original.
- **Beautify:** smoother, lighter, warmer skin; slimmer face, bigger eyes, smaller nose, a smile (on each face
  found); a reshaping brush and longer legs.
- **Layers:** other photos blended in (eight blend modes, faded edges), stickers, emoji, cut-outs of photos and
  texts (any downloaded Google font); moved, scaled and turned by hand.
- **Drawing:** pen, highlighter, neon, mosaic and blur; free strokes, lines, arrows, boxes and ellipses; an eraser.
- **Watermarks:** 38 designs (camera frames, film strips, captions) with the photo's camera, lens, exposure, time
  and place; fonts, colours, size, border, opacity.
- **AI tools** (models downloaded when first used, run on the device): background removal, tap to select (keep or
  remove), object removal by brush, enhance, super resolution, colorize, art styles, pencil drawing, face
  restoration.
- **Collage:** 2 to 9 photos in templates or laid freely; ratio, margins, spacing, corners, a colour or a blurred
  photo behind.
- Saved at full size, drawn and encoded by KompozR, the photo's EXIF kept.

How it is built, why, and what is done and left: [docs/design.md](docs/design.md). Worth reading before changing
something.

## Layout

```text
app/                    the app (on KompozR): screens, editor, player, the platform's bridge, thumbnails
  kompozResources/      strings (English, Turkish), fonts
crates/gallery-index/   the media index, free of any platform: items, groups, albums, selection, EXIF, places,
                        memories, the thumbnails' cache
crates/gallery-edit/    photo editing as data and pixels: the edit stack, render, crop, colour, layers, drawing,
                        watermarks, beautify, collages, export
crates/gallery-ai/      the on-device AI tools (ONNX Runtime) and their models' catalogue
crates/plyg-mpv/        libmpv bindings (the player, video frames and thumbnails)
android/                the Gradle project; Kotlin glue (GalleryBridge.kt: MediaStore, permissions, thumbnails,
                        the system's confirmations, opening from other apps)
scripts/                building libmpv for Android, the places' data, the sticker packs; uploading the models
docs/                   design and progress, the AirLink contract, measurements, licences of what the app carries
```

## Building

Needs Rust (stable; Cargo fetches [KompozR](https://github.com/kasimtmc/KompozR) at the tag `Cargo.toml` names, or a
local copy through a `[patch]` in your own `.cargo/config.toml`), and for Android the SDK, NDK 29.0.14206865,
`cargo-ndk` and the `aarch64-linux-android` target. libmpv for Android is built by `scripts/build-libmpv-android.sh` (see [docs/libmpv.md](docs/libmpv.md)).

```bash
cargo test --workspace
cargo run -p gallery                      # desktop, for development: shows ~/Pictures (or $GALLERY_DIR)
cargo run -p gallery -- photo.jpg         # one photo, as "open with" does
cargo ndk -t arm64-v8a --platform 30 rustc -p gallery --lib --crate-type cdylib --profile android
cd android && ./gradlew installDebug      # on the phone
```

## Data and licences

- Places: `crates/gallery-index/data/places.bin`, built by `scripts/build-places.py` from
  [GeoNames](https://www.geonames.org)' `cities5000` and `admin1CodesASCII` ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
- AI models: downloaded from [kasimtmc/plyg-models](https://huggingface.co/kasimtmc/plyg-models); their sources and
  licences are in its model card ([docs/models-README.md](docs/models-README.md)).
- Sticker packs (Fluent Emoji 3D, Twemoji, OpenMoji, Noto Emoji): downloaded from
  [kasimtmc/gallery-stickers](https://github.com/kasimtmc/gallery-stickers), each under its own licence
  ([docs/stickers.md](docs/stickers.md)).
- Fonts the app carries: [docs/fonts.md](docs/fonts.md).

## License

GPL-3.0-or-later (see [LICENSE](LICENSE)).

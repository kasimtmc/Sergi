# Design and progress

This is how Sergi (called Gallery until December 2026) is put together, why I made the choices I made, and where the work stands. If you want to change
something, read the part about it first: most rules here exist because the obvious way went wrong once.

## What Sergi is for

I wanted a gallery that does two things the one on my phone doesn't:

1. **Play almost any video**: AVI, WMV, FLV, MKV, DTS and AC3 audio, ASS/SSA subtitles, including what the system's
   player and ExoPlayer-based players can't open.
2. **Edit photos with AI tools that run on the phone**: background removal, tap to select, object removal,
   enhancement and super resolution, colorization, art styles, face restoration, beautify.

It also works with [Konrul](https://github.com/kasimtmc/Konrul), my app for moving files between a phone and a
computer: fling a photo to the computer, send a selection, open what arrives.
Konrul was called AirLink until 0.5.6; its technical ids keep that name (package `com.plyg.airlink`, the API's
permission and provider, the socket `airlink-api.sock`, the `Download/AirLink` folder).

## Rules I keep

- **Photos never leave the user's devices.** The only network traffic is downloading model files, sticker packs and
  Google Fonts, each when the user first asks for it. No photo, video, statistic or analytics goes anywhere. The
  `INTERNET` permission exists for those downloads only.
- **The original is never changed without asking.** An edit is a set of values until it is saved. Saving writes a
  copy by default (same album, `<name>_edited.jpg`); writing over the original goes through Android's own
  confirmation (`createWriteRequest`). Deleting, trashing and favouriting go through the system's requests too.
  A saved edit keeps the photo's EXIF but not the thumbnail in it: Android would show that one, and it would give away
  what was cropped or blurred. It keeps the photo's colour profile: the camera's photos are in Display P3, and
  without it other apps would show the edit pale.
- **Konrul's behaviour with other apps doesn't change.** Sergi talks to Konrul through a small contract
  ([konrul-contract.md](konrul-contract.md)) and Konrul's local API (API 5, one JSON line a request), never by
  Konrul reading the screen.
- **The grid stays smooth.** 20 000 items open in under a second and scroll at 120 Hz without late frames
  ([perf.md](perf.md)).
- **No cloud AI, no accounts, no cloud backup, no social feed.**

## Constraints

- **Rust on [KompozR](https://github.com/kasimtmc/KompozR).** Everything the app draws, encodes or lays out goes
  through KompozR: the screens, the editor's off-screen drawing, text, JPEG encoding. When KompozR lacks something, I
  add it to KompozR rather than pull in another library (no tiny-skia, ab_glyph or the like for things KompozR can
  do). Kotlin is kept to Android-only glue (`SergiBridge.kt`). I avoid Google and AndroidX libraries: the video
  editor exports with KompozR's transformer, and the player runs on KompozR's own Android engine, not ExoPlayer.
- **Android 11+ (minSdk 30), targetSdk 36, arm64-v8a only.** API 30 is the first with the trash and the system's
  delete and write confirmations.
- **GPL-3.0-or-later.** mpv and FFmpeg are built GPL, so every dependency must be GPLv3-compatible (KompozR is
  Apache-2.0, ONNX Runtime MIT). Konrul isn't affected: the two talk across processes.
- **AI models must allow commercial use** (Apache-2.0, MIT, BSD). I left out models whose licences don't: RMBG-1.4,
  CodeFormer, SDXL-Turbo, AnimeGAN, White-box Cartoon, Zero-DCE, nllb-clip. Models and licences:
  [models-README.md](models-README.md).
- **One version** in `VERSION`; Android's versionCode is major·10000 + minor·100 + patch, as in Konrul.
- **Strings** in English and Turkish only through `app/kompozResources` (no text in code).

## Architecture

### Crates

| Crate | What it holds |
|---|---|
| `crates/sergi-index` | What a media item is; day and month groups; albums; selection; EXIF; places (GeoNames data, named offline); memories; the thumbnails' disk cache |
| `crates/sergi-edit` | Photo editing as data and pixels: `EditStack` (one value per tool, not a list of operations), `History` (undo, redo, a slider's live value), `render`, geometry, colour, layers, drawing strokes, watermark settings, beautify, collages, video edits, export |
| `crates/sergi-ai` | The AI tools on ONNX Runtime (`ort`) and the models' catalogue (files, sizes, SHA-256, features) |
| `crates/plyg-mpv` | libmpv bindings: the client API loaded at run time with `dlopen`, a safe handle, events on a thread of their own, and the player's pure logic (state, drag-to-seek, levels, speeds) |
| `app` | The KompozR UI, the platform bridge, thumbnail workers, downloads, the search and places indexes, and what is drawn with KompozR (watermarks, layers, drawing, collages) |

The crates don't depend on a platform and are unit-tested on the desktop, most of them against real files and, where
a model is present, real models (tests skip when a model is missing). Put logic that can be tested without a screen
in a crate; keep drawing, gestures and the platform in the app. `plyg-*` crates don't depend on Sergi: my other
apps will use them.

### The platform bridge

`app/src/platform/mod.rs` is the trait the app sees: the library, permission, thumbnails, the cache and data folders,
delete/trash/favourite, save a copy, overwrite, share, Konrul. `android.rs` implements it with JNI calls into
`SergiBridge.kt`; `desktop.rs` is Linux's (see [Linux](#linux)).

- Konrul's local API is one JSON line each way on both: on Linux over its socket, on Android through KompozR's
  `ContentResolver.call` to Konrul's provider (method `request`, the answer in the bundle's `response`), so its
  status, devices and transfers come the same way everywhere. The lines are KompozR's JSON elements
  (`kompoz-json`, kotlinx.serialization's), as is every other JSON Sergi reads (sticker packs, the font list).
  Sending from the phone still goes through Konrul's intent, which carries the files' read grants.

- MediaStore rows cross JNI as UTF-8 text, one item per line, tab-separated in `MediaItem`'s field order
  (`sergi_index::media_from_rows` skips bad lines). It's simple and fast enough for 20 000 rows.
- A `ContentObserver` tells Rust the library changed; Rust waits 300 ms (a camera burst becomes one read) and reads
  again. The last read is kept in `cache/library.tsv` and shown first on the next start, so the grid appears before
  MediaStore answers.
- Items without a date taken fall back to their modification time, so they land on the right day instead of the top.
- Permission is three-state (none, partial "selected photos", full); partial access shows a bar asking for all.
- Files are read by path (Android 11+ allows it with the media permission); videos from other apps come in as
  `fd://N` from a detached `ParcelFileDescriptor`.

### State

UI state is KompozR's `MutableState`. Small app-wide states live in statics behind `OnceLock` (`settings.rs`,
`pins.rs`, the collage screen's open state, the models' screen); reading one in a composition recomposes it when it
changes. Settings (`settings.txt`) and pins (`pinned.txt`) are plain text files in the app's data folder.

### How an edit becomes pixels

```text
EditStack ──render()──▶ RgbaImage ──KompozR draws over it──▶ ImageBitmap ──encode_jpeg──▶ file
            (beautify, geometry,      (layers, drawing strokes,              (EXIF copied from the
             colour, filters)          watermark)                              original, orientation 1)
```

- `render(src, stack, max_side)` is pure Rust and runs on a worker. The preview runs it on a copy no bigger than
  1600 px (30 ms after the last change, so a slider drag renders once), saving on the full-size picture. Both go
  through the same function, so what is saved is what was seen.
- Photos are read with their EXIF orientation applied (`load_oriented`); the saved file gets the original's EXIF
  (camera, time, GPS) with the orientation set to 1, because the pixels are turned now.
- Layers, strokes and watermarks are data in the stack, positioned as fractions of the picture so a crop or a smaller
  preview keeps them where they were. KompozR draws them: on screen in a `Canvas`, and for saving into an off-screen
  `ImageBitmap` (`Canvas::from_image`) on the UI thread. KompozR tiles bitmaps bigger than the GPU's textures (up to
  32768 px), so a 200 MP save works.
- A picture with see-through parts (a cut-out) is saved as PNG, everything else as JPEG at quality 92
  (85 or 100 if the user chose so in the settings).

### Threads

- The UI thread runs KompozR's composition and all drawing, off-screen drawing for saves included.
- `with_context_background(Dispatchers::IO | Default, …)` runs decoding, `render`, AI models and file writes.
- Thumbnails have three workers. They take the newest request first (what the user stopped on after a fling) and skip
  cells that left the screen. A failed thumbnail is remembered (a `.fail` file) so a broken file isn't retried
  forever, except for a file changed in the last minute (just saved over, maybe still being written): that one is
  retried a few times and its failure isn't kept.
- mpv's events arrive on mpv's own thread and are turned into KompozR state.

## Browsing

- **Grid** by day and month; a pinch changes the density (two steps, ×1.25 / ×0.8 gathered). Thumbnails are 256 px,
  512 px for the two biggest densities, made with `ContentResolver.loadThumbnail`; a video the system can't make one
  of gets a frame from KompozR's engine a tenth of the way in (`player::kompoz_frame`, its frame decoder taken on the
  UI thread for the workers), and what only mpv reads (AVI, WMV…) one from mpv. Cached on disk up to 500 MB, least
  recently used out first.
- **Home screen's glass:** the tabs float in a frosted pill at the bottom, and the top (the status bar and the
  buttons) is a frosted band the grid passes under, blurred most at the edge and less further down, as on iOS
  (`ui/shell.rs`, KompozR's progressive blur behind it), fading out over a short fringe below the buttons. On the phone, behind
  everything, on the home screen and in albums, is the newest picture of what is shown, blurred until only its colours
  are left, under a veil of the theme; a mostly white picture would wash it out, so it gives way to our own warm
  golden glow, and without pictures the theme's colours glow instead. A switch in the settings ("Background colour
  from photos") turns the picture's colours off for good: then it is always our own ground: a picture of ours, small and
  blurred so only its colours are left (`kompozResources/drawable/ground_*.jpg`), faint mauve, teal and warm brown glows in
  the dark on a dark theme, pale sky, sea green and a warm sand on a light one. The viewer has the same ground, from the photo on screen (a file
  another app opened, outside the library, has ours), fading in as the picture flies in and out as it is pulled down;
  its top and bottom bars are lightly frosted by the theme, light with dark icons on a light theme and dark with light
  ones on a dark theme.
- **Icons** are coolicons' bulk-round style, the set every app of the Yurt design line draws (MIT, Kryston Schwarze;
  `app/licenses/coolicons.txt`, shipped with the packages): each body at 40 % of the colour, its details whole, tinted
  by the theme like any icon. `ui/icons.rs` holds them as vectors, named for the Material icon each took the place of;
  `scripts/build-icons.py` makes it from the set's SVGs (the list of which icon is which is there). A favourite's heart
  is drawn whole. The player's skip buttons lost the seconds Material's icons showed (the button's description still
  says them).
- **A button that is only an icon** says what it does in a tooltip, its description's text (`ui/tip.rs`: `TipIcon`
  in place of the icon, the tooltip's anchor filling the button): the mouse over it shows it at once, a long press on
  the phone. A test reads the UI's sources and fails on an icon button without one.
- **Menus, sheets and the settings are glass** (`ui/glass.rs`): what is under them is blurred, under a veil of the
  theme's surface, dark on a dark theme and light on a light one, a little thicker on a light one so dark text stays
  readable over a bright photo. That goes for every dropdown menu (the viewer's More, the editor's Save, the player's
  speeds), every bottom sheet (details, Konrul's devices, the player's tracks) and every dialog (`glass::dialog`). A sheet's glass is inside it, under
  its handle, so it moves with the sheet. The settings open over the home screen as a whole pane of glass, thicker
  still since it is all text; the home screen stays under them, its place kept. The editors' sheets (stickers, emoji,
  signature, the video editor's clips) are dark glass whatever the theme, as the editors are. The albums' cards, the
  devices and the More list are the same glass by the theme.
- **Selection:** a long press starts it, a drag after it selects the run under the finger. The bar shares,
  favourites, trashes, restores, sends with Konrul and makes a collage (2–9 photos).
- **Albums of your own** (`sergi_index::filing`, `ui/filing.rs`): an album is a folder. The selection's bar and the
  viewer's More menu move or copy items into an album there is or a new one; the Albums title's "+" names a new one
  and then asks what goes in it (an empty folder isn't an album the system lists). New albums are made in Pictures
  (Linux: the library's first folder). On Android a move is MediaStore's RELATIVE_PATH changed after the system's
  confirmation, a copy a new row; MediaStore takes photos only under DCIM/ and Pictures/ (videos under Movies/ too).
  Linux keeps a moved file's change time and its favourite. Hidden albums, the locked album and encrypted items
  aren't offered.
- **Another device's pictures** (Konrul API 5, `konrul.rs`, `remote.rs`, `ui/remote.rs`): the paired devices
  online now are listed in Albums, each opening a grid of its photos and videos, newest first, 120 at a time. Their
  thumbnails and a photo opened whole are kept in `cache/remote/`; a video plays from Konrul's stream on 127.0.0.1
  (Android allows plain HTTP to that address only), without being downloaded. "Save here" has Konrul bring the
  file into Pictures/Sergi in the background: the screens stay free, their bars showing a thin line and "1/3" while
  it comes. A computer shows its pictures only with "Share my files"
  on in its Konrul, a phone only with Konrul's access to all files; each says so.
- **Viewer:** one page per item; pinch and double-tap zoom; a drag down closes it (past a fifth of the height). A picture grows out of
  its cell in the grid and goes back into it on closing (`ui/flight.rs`); its thumbnail shows until the photo is decoded. If the
  library changes under it, it stays on the same item, or the next one, and closes when none is left.
- **Motion photos:** a photo with a short video in its file (Google's, Samsung's and HEIC's ways,
  `sergi-index/src/motion.rs`) is found in the background and kept in `motion.tsv`. It is in both the photos' and the
  animated pictures' tabs; the viewer plays its video over it once.
- **Albums:** "Kinds" on top: where they came from by their folder (`sergi_index::source`: the camera's, photos and
  videos both; screenshots; screen recordings; downloads; the rest as "Other", each shown once it has any), then all
  the photos, all the videos and the favourites; pinned albums as cards after them. Under them the albums (folders,
  the camera's and the screenshots' left to the kinds) with "+" for a new one, then memories, people, the other
  devices and More (duplicates, the trash).
- **Places:** each item's GPS (EXIF, a video's container) is named on the device from GeoNames' `cities5000`
  (`places.bin`, built by `scripts/build-places.py`) and kept in `places.tsv`. Android only shows GPS with
  `ACCESS_MEDIA_LOCATION`.
- **Memories** (`memories.rs`): "on this day" in earlier years, and trips: 3 to 12 days in a row away from home, home
  being where most photos were taken (grouped by country abroad, by province at home).
- **Search:** SigLIP 2 (base, patch 32, 256 px) puts photos and text in one 768-dimensional space. Every item's vector
  is made in the background from the grid's own 256 px thumbnail (no extra decoding), newest first, and kept in
  `cache/search/<id>_<modified>.vec` (3 KB each, about 61 MB in memory for 20 000 items). A query matches in Turkish
  or English; "İSTANBUL" and "istanbul" are the same. I picked SigLIP 2 for speed: mSigLIP B/16 is better in Turkish
  but four to five times slower, nllb-clip is non-commercial.
- **Text in photos** (`texts.rs`; the viewer's More → Read text): once its models are on the phone, every photo's
  text is read in the background from a 1280 px copy made for it (not kept), newest first, and kept in
  `cache/texts.tsv`. Search shows the photos with all of the query's words in them first, then SigLIP's; case and
  Turkish letters don't matter ("seker" finds "Şeker"). The viewer reads the photo itself, at full size, and the text
  can be selected or copied whole.
- **People** (`people.rs`, Albums): once their models are on the phone (Albums → More → People asks for them), every
  photo's faces are found (YuNet) at 1024 px from a copy made for it (not kept), each at least 40 px wide turned into
  SFace's 128 numbers, and kept in `cache/faces.tsv` (as signed bytes: 256 hex characters a face). The faces are
  grouped into people again every 50 new photos and at the end: a face joins the person whose faces' mean is closest
  if the cosine is at least 0.40, else starts one; people that close to each other are joined; someone needs 3 faces.
  Each shows their biggest face (a square 1.6 times the face, 192 px, `cache/people/`). A long press names them;
  names are the user's (`people.tsv` in the app's data), kept by face, so a person keeps theirs when the groups are
  made again. Nothing leaves the phone.
- **Duplicates** (`duplicates.rs`, Albums → More): every photo's 64-bit difference hash (a 9 × 8 grey copy, each pixel
  lighter than its right neighbour or not), made in the background from the same 256 px thumbnail and kept in
  `cache/dupes.tsv`. Hashes at most 6 bits apart are the same photo (saved again, sent back by a messenger, resized,
  recompressed). In each group the copy with the most pixels stays, then the biggest file, then the oldest; the
  others come marked, a tap changes that, and one button moves the marked ones to the trash. No model is needed.
- **Opening from other apps:** `ACTION_VIEW` for `image/*` and `video/*`. A photo found in MediaStore opens in the
  normal viewer, otherwise in a single viewer; a video opens in Sergi's player.
- **Settings:** the language (the system's, Turkish or English; KompozR's texts are provided in the chosen one at the root, and Sergi's own resources follow their locale, so the whole UI changes at once), theme (automatic, light, dark) and system colours, which KompozR makes from the wallpaper's main colours (not Android's own palette). The editor, the
  player and the collage screen are always dark: colours are judged better on dark.

### Hidden albums

An album hidden in the settings leaves the grids, the albums, the memories, the search, the pickers and the trash:
`Root` splits the library in two, and the hidden part goes only to an area of its own (`ui/hidden.rs`), with its own
trash. The viewer gets the whole library, so a photo another app opens still shows.

A shield button beside More in Albums, there only when something is hidden, opens them as album tiles; which albums are
hidden, the lock and the encryption are on a settings page.

Single photos and videos go under the same lock without hiding their album: "Move to locked album" in the selection bar
and the viewer's More menu puts them in the Locked album, one album of its own in the area (`locked.rs`: their ids in
the settings, shown there as if in a folder of their own; encrypted too if that is on). "Take out of locked album"
puts them back where they were.

The area has a lock, on by default (`vault.rs`):
- **The user's own PIN**, 4 to 8 digits, typed on the app's own pad. It is kept as a salted Argon2id hash (19 MiB, 2
  passes, its costs written beside it); a PIN kept before as a SHA-256 repeated 100 000 times still opens, and is
  kept anew with Argon2id the first time it is typed right. After five wrong tries the pad waits 30 s, then twice as long each time, up to an hour; the count is written
  before a try is looked at, so closing the app doesn't reset it. Without encrypted files there is no way to recover a PIN: a reset through
  the phone's lock would let in anyone who knows the phone's code.
- **The phone's lock** (fingerprint, face, PIN, pattern), through KompozR's authentication prompt (`lock.rs`:
  whether something is enrolled is checked as the app comes to the front, since the vault decides by it).

It locks again when the app leaves the screen. What was open stays under the lock, so an unsaved edit isn't lost.
While the area is open or asked for, the window is kept out of screenshots, recordings and the recent apps
(KompozR's `Modifier.secure_window()`, `ui::hidden::KeepSecret`), and behind the lock Konrul's fling gets nothing.
If the lock is on but there is nothing to ask for (no PIN yet, or the phone's lock was removed), the area opens and
says so.

Outside the area the app is only blurred and darkened as it leaves the front (`ui/privacy.rs`, a setting, on by
default), so the recent apps show nothing readable and screenshots still work. A video on mpv is covered in black instead:
mpv draws on a surface no blur reaches. Under what Sergi opens itself (the share sheet, a delete's question) it stays
readable, and on Android 13+ the system keeps no picture of it meanwhile. The moment is
`onTopResumedActivityChanged`: after a swipe, `onPause` comes a second late and right before the stop. A floating
window over Sergi looks the same at first, so the blur goes after 3 s if Sergi is still running.

The lock guards the area in Sergi, not the files. A second switch, off by default, encrypts the files too, so other
apps no longer see them (`safe.rs`, `crates/sergi-vault`):
- **The store.** One file per photo or video in the app's own `noBackupFilesDir`: ChaCha20-Poly1305 in 64 KiB pieces,
  a key of its own from the master key, its thumbnail and MediaStore row inside. There is no index to lose.
- **The keys.** A random master key, sealed twice: by an Android Keystore key, and by a 25-character recovery code
  shown once. The code also replaces a forgotten PIN. The PIN itself encrypts nothing: four digits are too few.
  The key is never copied by chance: each copy (the open area's, a running job's, a file's reader) is made on purpose
  and wiped from memory when it ends, as are the keys made from it and what the key store or the code opened.
- **In.** The original is read with its GPS (`setRequireOriginal`), sealed, read back and compared by SHA-256; then
  the system asks before it deletes the originals, up to 200 files or 4 GB at a time. A run cut off in between is
  settled the next time the area opens: if the original is still there and the same, the copy goes.
- **Out.** Written as a pending MediaStore file in its old folder (or Pictures/Sergi, if apps can't write there),
  compared, published, and only then removed from the store.
- **Viewing.** Photos are decoded from memory, videos played through a proxy file descriptor that decrypts as it is
  read; nothing decrypted is written to disk. GIFs are encrypted too, and on Android HEIC and AVIF photos (KompozR
  decodes them from memory there; animated HEIC and AVIF stay out). Editing, sharing and Konrul need the file taken
  out first.

Uninstalling the app or clearing its data loses the encrypted files; the switch says so before it turns on.

## Video

### Player

Two engines behind one screen (`app/src/player`, `app/src/ui/player.rs`). A video opens on KompozR's own engine
first: on Android that is its MediaCodec engine (the phone's decoders, AAudio for sound, no ExoPlayer; I leave
KompozR's `:kompoz-media` module out of the Gradle project on purpose). What it can't play goes to libmpv, from the
position it had: containers Android doesn't read (AVI, WMV, FLV, RMVB, MPG… by extension, or when KompozR's engine
refuses the file) and sound the phone can't decode (DTS, AC3 on most phones: the media has audio tracks but none
plays). The screen talks to both through one `Engine` trait, so the controls, gestures, tracks and picture-in-picture
are the same.

KompozR's video is drawn as its content (`VideoSurfaceType::Texture`), so pinch-to-zoom works on both engines. Before a
video opens, KompozR's `probe_media` tells its sound: DTS, and AC3 or E-AC3 in Matroska, go straight to mpv until
KompozR's engine plays them.

The viewer shows a video's labels at its top left ("Dolby Vision", "HDR10", "HLG", "4K60"…, `video_format.rs`),
read with `probe_media` too.

libmpv with FFmpeg is built for arm64 from mpv-android's scripts ([libmpv.md](libmpv.md)); the binaries aren't in git.
mpv draws straight into a surface (`vo=gpu`, `gpu-context=android`, `wid` = the `android.view.Surface` of KompozR's
`AndroidExternalSurface`, behind the window), and the KompozR controls are drawn over it, so no frame is copied.
Its FFmpeg has no HEVC or VVC decoder of its own: HEVC is always the phone's (MediaCodec), so Sergi needs no HEVC or
VVC licence ([libmpv.md](libmpv.md#no-hevc-or-vvc-decoder-of-its-own)).

Options: `hwdec=mediacodec,mediacodec-copy`, `ao=audiotrack,opensles`, `keep-open=yes`, `idle=once`,
`input-default-bindings=no`. When the surface goes away mpv gets `vo=null` and drops `wid`, so nothing leaks when the
user leaves.

The player, the editors and the collage are always dark, in the system's dark colours when system colours are on
(`settings::dark_scheme`); the progress bar is the app's own slider in the theme's primary colour, and the speed
button opens a menu of every speed. Controls hide after 3 s of playing. Gestures: a tap shows or hides them, double tap seeks 10 s, a horizontal drag
seeks (the full width is 90 s, or the whole video if shorter), a vertical drag changes brightness on the left and
volume on the right, two fingers zoom 1–4×. Audio and subtitle tracks, external subtitle files, speed (0.25–4×),
loop, rotation follows how the phone is held, full screen by its button, picture-in-picture by its button or when
the user leaves while it plays. ASS subtitles get Roboto so Turkish letters show.

### Video editor

A timeline of frames (KompozR's frame decoder, mpv for what it can't read) scrolls under a fixed playhead. Parts can
be split, deleted and trimmed by their yellow handles, each with its own speed and volume; the whole can be turned and
muted, and adjusted and filtered like a photo (the per-pixel tools only, as one 33³ 3D LUT: an mpv shader in the
preview, KompozR's `SingleColorLut` in the export). It can be cropped, freely or to the photo editor's ratios, with
the same frame and corner handles (`ui/video_crop.rs`): the crop is kept as a part of the picture as shown, turns
along with it, is mpv's `video-crop` in the preview and KompozR's `Crop` in the export. Texts go over it
(`ui/video_text.rs`): each placed by its centre and sized as a fraction of the picture, with a colour, bold and a
plate, shown from one time of the edit to another; KompozR's text drawn over the preview, its `OverlayEffect` of
`TextOverlay`s over the whole composition in the export. Other videos from the library can be added as parts
(moved earlier or later like any part), fitted into the edited video's frame by a `Presentation` in the export; the
preview opens each part's file as it comes. Music picked from the phone's files is copied into the cache and plays
under the whole, looped, at its own volume: a second mpv in the preview, a second looping sequence of its sound in
the export.
Undo and redo work as in the photo editor. Saving writes a copy next to the video:

- only cut, turned or muted (one part of the video itself, not cropped, no texts or music): no re-encoding (`MediaExtractor` + `MediaMuxer`), seconds, no quality
  lost; the start snaps to the keyframe before it;
- anything else: re-encoded to HEVC by KompozR's transformer (`video_export.rs`: the edit as a composition of the
  source's parts, each at its speed and volume, all turned, muted and coloured alike), with a progress percentage.
  Android's MediaStore insertion stays in `SergiBridge.kt`.

Things to know: MediaMuxer only writes MP4/3GP, so MKV, AVI and WMV can't be cut without re-encoding. HDR stays HDR
(HEVC Main 10, PQ or HLG), colour table included; a phone's Dolby Vision video is written as its HDR10/HLG base.

## Photo editor

Tabs, in order: AI, Crop, Adjust, Filters, Beautify, Layers, Draw, Watermark. Leaving with unsaved changes asks
first; a button shows the original while held.

### Crop, adjust, filters

**Crop.** Free, the original's, the screen's (upright or lying) or a fixed ratio, kept while a corner is dragged; the
frame moves when dragged from inside. Straighten (−45° to 45°), perspective (horizontal, vertical), bend (as a lens
does) and free edit, which pulls the photo's own corners and edges, are one warp (`sergi-edit/src/warp.rs`): all but
the bend come down to where the four corners go, so it is a single projection. The result is cut to the biggest
rectangle of the photo's shape inside, so no empty edge shows. Quarter turns and the mirror take the warp along.

**Adjust.** Values run from −1 to 1, or 0 to 1 for effects there is only more or less of; 0 does nothing.
- Light: exposure, brightness, contrast, lightness, highlights, shadows, light range, dark range.
- Colours: saturation, vibrance, curves (all channels, red, green, blue), HSL for eight colours, warmth, tint, posterize
  (`grade.rs`).
- Details: fade, sharpness, clarity, vignette, grain, noise reduction, sketch, dispersion, noise (`detail.rs`). Their
  sizes are fractions of the photo, so the preview shows what is saved (all but sharpness).

Eight filters (vivid, warm, cool, mono, sepia, faded, drama, film) with a strength.

### Beautify

`sergi-edit/src/beauty.rs`. It works on the picture the edit starts from, before the crop and colour, and the tab
shows that picture uncropped so touches land where they look.

- **Skin:** smoothing that keeps edges (each pixel blended with a blur of itself less where it differs a lot from it,
  so eyes, brows and lips stay sharp), lightening and warming, all on a skin mask: skin colour in YCbCr, near the
  faces found (a little everywhere when none were).
- **Face:** slimmer, bigger eyes, smaller nose, a smile, as soft warps round each face's five points (eyes, nose,
  mouth corners) from YuNet, applied to every face at once. Only YuNet (232 KB) is needed; it downloads as a feature of
  its own, apart from the 340 MB face restorer.
- **Body:** a reshaping brush (each drag move is a `Push`, summed) and longer legs (everything under a line stretched
  down, the picture taller; `Beauty::unstretch` maps touches back). I left out an automatic body slimmer: it would need
  the 190 MB person matte and isn't reliable.

### Layers

`sergi-edit/src/layers.rs`, `app/src/layers`. Other photos blended in (normal, multiply, screen, overlay, soft
light, lighten, darken, difference; edges faded by a radial mask), our own drawn shapes, emoji and emoji packs, sticker packs (with a white die-cut edge),
cut-outs (the subject of a photo found by BiRefNet, cropped, kept in the app's data), and texts in any downloaded
Google font, with a plate behind if wanted. Each is placed by its centre, width and turn as fractions of the picture.
A tap chooses a layer, two fingers move, scale and turn it, a pause makes the gesture one undo step; a double tap on
a text edits it in place with the keyboard. A layer not blended normally, or feathered, is drawn in a layer of its
own (`save_layer`) so its blend mode applies to it alone.

### Drawing

`sergi-edit/src/markup.rs`, `app/src/markup.rs`. Pen, highlighter (see-through, multiply, so text under it stays
readable), neon (a glow of wider faint strokes under a bright core), mosaic and blur (the photo made small with KompozR
by halving it again and again, drawn back into the stroke's shape with `SrcIn`: unsmoothed for mosaic, smoothed for
blur). Free strokes (smoothed through their midpoints), lines, arrows, boxes, ellipses; a mosaic or blur box or
ellipse is filled. The eraser removes whole strokes it touches. While a finger draws, the stroke is the history's
live step; letting go makes it a step. Order on the picture: photo, layers, strokes, watermark.

A signature (`ui/editor/signature.rs`) is written on a pad, kept as a see-through PNG to use again, and laid on as a
layer; so it is offered under Layers only, not here.

The sticker, emoji and signature pickers open in a sheet over the editor, the picture still in sight above it; the
photo pickers keep the whole screen. A text is written where it stands on the picture: a field of the layer's own
font and size lies over it, its letters see-through, so only its cursor shows and the layer itself redraws with each
letter.

### Watermarks

`sergi-edit/src/watermark.rs`, `app/src/watermark`. 38 designs in 9 categories (strips, camera frames, film,
captions and more), filled from the photo's EXIF (camera, lens, focal length in 35 mm terms, exposure, time, place) and
the phone's own sold name. Settings: place and alignment, size, what to show, date format, custom text, font
(bundled or any Google Font), theme, border, opacity, a badge. When texts don't fit side by side they are shrunk
together. Google Fonts are listed from fonts.google.com's metadata, each name drawn in its own letters, and a family's
regular and bold files are downloaded on first use (`app/src/gfonts.rs`).

### Collage

`sergi-edit/src/collage.rs`, `app/src/collage.rs`, `app/src/ui/collage.rs`. 2 to 9 selected photos in templates
(rows or columns of 1–4, even or with a single photo bigger; templates that would draw the same cells are listed once)
or laid freely as layers. Ratio (1:1, 4:5, 3:4, 9:16, 16:9), margin, spacing, corners (one radius for every cell,
measured on the whole collage, shrunk only where a cell is too small), and a colour or a blurred photo behind. A
cell's photo always covers its cell; it is dragged and pinched inside it, swapped with another cell or replaced from
the library. Saved as a new JPEG beside the first photo, 3600 px on its longer side, with the photos read at a size
that depends on how many there are.

## AI tools

`crates/sergi-ai`, `app/src/ui/editor/ai.rs`, `app/src/downloads.rs`. ONNX Runtime comes from `ort` on the desktop
and from the `onnxruntime-android` AAR's library on the phone, loaded at run time. Each tool is a pure function
(picture in, mask or picture out) and runs on a worker; its result becomes a new full-size base of the edit, so colour
and crop still apply and undo goes back past it.

| Tool | Model | How it runs |
|---|---|---|
| Background removal, cut-outs | BiRefNet lite 512 | The 1024 export reached 7.3 GB on the phone and got the app killed at 6 GB; the 512 one peaks under 2 GB |
| Portrait blur (light, medium, strong) | BiRefNet lite 512 | The subject's matte keeps it sharp; behind it is blurred at a quarter size, weighted by the background alone (so the subject doesn't glow into it), radius up to 3 % of the longer side (`sergi-edit`'s `portrait`) |
| Sky replacement (six painted skies) | U²-Net for skies (skyseg) | The sky's mask at 320 px; the painted sky (gradients, a sun's glow, noise clouds, stars: no picture files) covers the picture down to the lowest sky, and the rest takes a quarter of the change between the old sky's light and the new one's near the horizon (`sergi-edit`'s `sky`). Less than 2 % sky: "no sky found" |
| Tap to select (keep or remove) | MobileSAM | The picture is encoded once (the slow part); each tap only runs the decoder |
| Object removal by brush | big-lama | Run on the region round the mask, scaled so the hole is about 200 px in the model (longer side 384–1024); at 1024 a big hole came out as grey haze. Fine grain lost by scaling is put back from around the hole; on a plain ground the fill's tone is taken from the ground |
| Enhance | Real-ESRGAN general x4v3 | ×2 up to 1024 px; bigger photos are cleaned at half size (at most 1536) and come back at their own size; 256 px tiles with 16 px overlap |
| Super resolution | Real-ESRGAN general x4v3 | ×4 up to 1000 px, else ×2, at most 6000 px on the longer side; works on at most 1500 px |
| Colorize | DDColor tiny | Colours found at 512 from the lightness, put back with the photo's own full-size lightness, so no detail is lost |
| Art styles, pencil drawing | fast neural style (5 styles), Informative Drawings | Longer side 1024, back at full size. The style models declared a fixed 224×224 input; `scripts/free-onnx-dims.py` freed their height and width |
| Face restoration | YuNet + GFPGAN 1.4 | Each face aligned on FFHQ's 512 template by its five points, restored, put back with feathered edges |
| Beautify's face points | YuNet | |
| Content search | SigLIP 2 (int8) | See browsing |
| People | YuNet + SFace | Each face aligned on ArcFace's 112 template by its five points; RGB 0–255, as OpenCV's own. See browsing |
| Text recognition | PP-OCRv5 mobile det + Latin mobile rec | Text found at most 960 px on the longer side (DBNet's map, boxes over 0.3 joined, kept over a 0.6 mean, grown by area × 1.5 / perimeter); each box read at 48 px high (CTC), lines under a 0.5 score dropped. Upright text only. The Latin reader has Turkish letters |

Only one of the big models (BiRefNet, big-lama, DDColor) stays loaded at a time, and ONNX Runtime's CPU arena is off
so memory goes back after each run: the phone kills the app around 6 GB. Every tool keeps the picture's alpha.

**Downloads.** Models aren't in the APK. The first time a tool is touched (not when the app or the tab opens), the
user is asked to download it, with its size; after that it runs by itself. Files come from my Hugging Face repository
[kasimtmc/plyg-models](https://huggingface.co/kasimtmc/plyg-models); Kotlin downloads them into a `.part` file (going
on with a `Range` request after an interruption), Rust checks size and SHA-256 and only then puts the file in place.
A file that doesn't match is deleted: a broken model can crash ONNX Runtime. A model two features share (YuNet) stays
when one of them is deleted. The models' screen lists what is on the phone and deletes it.
`scripts/upload-models.sh` checks the files against `models/SHA256SUMS` and uploads them with the model card.

## Stickers

Two kinds of third-party packs, packed by `scripts/build-sticker-packs.py` into one file each and downloaded on
demand from [kasimtmc/gallery-stickers](https://github.com/kasimtmc/gallery-stickers) ([stickers.md](stickers.md)):
emoji sets (Fluent Emoji 3D, Twemoji, OpenMoji, Noto Emoji) under Emoji, beside the system's own, and real stickers
(Clovlets, Sticker Library, Kenney's animals and emotes, all CC0) under Sticker, beside our shapes. The emoji sets
used to be the stickers, and they looked like emoji, not stickers; a pack's list entry now says its kind, and one
that doesn't is emoji. A sticker, our shapes and a cut-out get a white die-cut edge with a light shadow when put on a
photo (the picture's silhouette laid round on three rings; a shape's path stroked), switched off in its panel. A
sticker put on a photo is copied out of its pack, so removing a pack leaves edits as they are.

## Linux

The desktop version is Linux only, a whole gallery rather than a viewer. Its library is what I keep myself, since
there is no MediaStore to ask.

- **Folders.** The user's Pictures and Videos by default, as the desktop names them (XDG's user folders:
  `~/Resimler` on a Turkish desktop; KompozR's `user_dirs`); Settings → Library adds and removes others. `$SERGI_DIR`
  makes one folder the whole library, for development.
- **Watching.** The library's folders are watched while Sergi runs (KompozR's `folder-watch`, inotify): a photo or
  a video that comes, goes or is renamed, or a folder, reads the library again, so a new file shows up without a
  restart; a disk plugged in or taken out does too (KompozR's `storage-volumes`).
- **Index.** `sergi_index::scan` walks the folders and keeps the last walk in `cache/library.tsv`; a file whose
  size and modified time didn't change is reused as it was, so only new or changed files have their headers read
  (`sergi_index::probe`: the type by extension, the taken time and size from EXIF and the header, no pixels). A
  folder that isn't there, such as a disk not plugged in, keeps its items marked offline, so favourites and hidden
  albums still know them when it comes back.
- **Thumbnails** are decoded here, turned by their EXIF and written as JPEG; a video's frame comes from KompozR's
  engine (GStreamer), from mpv only for what GStreamer can't read.
- **Favourites** are kept by path in `favorites.txt` in Sergi's data folder.
- **Trash.** Sergi has its own, 30 days like Android's (`sergi_index::trash`): a file is moved within its own disk
  into `files/`, with a note of where it was and when in `info/`. Restoring puts it back, or into `Pictures/Sergi`
  if its folder is gone. Settings → Library chooses a trash on each internal disk (`.sergi-trash` at the top of the
  disk) or a single one on Sergi's disk (a file of another disk copied into it). Which disks are the computer's own
  comes from KompozR's storage volumes: files on USB disks, cards, network shares and disks it doesn't know aren't
  trashed; Sergi asks and deletes them for good.
- **Confirmation.** Where Android's system asks before deleting for good or writing over an original, Sergi asks
  itself (`platform::ask`, `ui::confirm`), and the answer comes back through the same request codes, so the screens
  don't know which platform asked.
- **Folders on disk.** Data in `~/.local/share/sergi` (models in `models/`), cache in `~/.cache/sergi`, following
  `$XDG_DATA_HOME` and `$XDG_CACHE_HOME`.
- **A wide window.** The home screen keeps the phone's layout: the tabs in the pill at the bottom, search and settings
  at the top right (no sidebar). From 600 dp wide the grid takes as many 180 dp columns as fit (2 to 12); Ctrl +
  wheel changes them by hand, until Settings' columns change. The choices with no UI in them are in
  `sergi_index::wide`.
- **The window.** The Yurt design line's window: the desktop's own title bar and buttons, the window's inside frosted
  glass. The window is transparent and KompozR's backdrop blurs what is behind it. Over the glass lies the theme's
  colour (a little white on a light theme, a little black on a dark one, the wallpaper's where the theme takes it):
  75 % on a light theme and 65 % on a dark one, the line's strengths. No picture lies under the screens on a desktop (not
  Sergi's own ground, a photo's colours or the home screen's glows, which are the phone's; the setting for a photo's
  colours isn't shown), and the screens' own grounds are clear: only the glass. Where the system doesn't blur (GNOME, Windows 10), the
  colour is 92 %.
- **Mouse.** Ctrl-click adds or removes a photo, Shift-click selects the run from the last one; a drag from empty space
  draws a selection box (Ctrl keeps what was selected). Right-click opens a menu: open, edit, favourite, move to trash,
  show in folder (the desktop's file manager, the files selected), copy path. Over a playing video the controls hide
  after the mouse has rested 3 s and come back as it moves; in full screen the cursor hides with them.
- **Drag and drop.** A photo or video dragged from the grid with the mouse goes to another app as a file (a path on
  a desktop, MediaStore's content URI on Android), the whole selection when the dragged one is in it. Nothing of a
  hidden album, the locked album, an encrypted file, the trash or a missing disk is ever dragged out. Photos and
  videos dropped on Sergi from another app are copied in: into the album open, if it is an album that isn't hidden or
  locked, else into Pictures/Sergi; other files are left out, and a name already taken gets a number. While a drag
  is over Sergi, a frame says "Drop here". On Android the dropped files are opened as they are dropped (the system's
  permission lasts only that long) and copied on a worker. Sergi's own drag dropped back on it copies nothing.
- **Keyboard.** The arrows, Home, End, Page Up and Page Down move a ring through the grid (Shift selects along),
  Enter or Space opens, Delete trashes, Ctrl+A selects all, Esc clears the selection or goes back. In the viewer left
  and right turn the page, + and − zoom, Ctrl+0 shows the whole picture, Space plays a video, the wheel zooms about the
  pointer, F11 takes the window full screen and back (Escape leaves full screen first; closing the viewer ends it).
- **The editor** on a wide window puts its tools in a column on the right of the picture.
- **What Linux has.** The screens ask the platform what it has (`platform::Feature`) instead of showing everything:
  sharing, Konrul's fling, the recent apps' blur, the phone's lock and "use as" aren't offered on Linux for now (the
  video editor only where videos can be exported), and a settings file from the phone is read as what Linux has.
- **Konrul** through its local API's socket (`$XDG_RUNTIME_DIR/airlink-api.sock`), while Konrul runs: "Send to
  device" with its progress, the device chosen in the settings, and another device's pictures.
- **Videos** play in the window on KompozR's own engine (GStreamer), or on mpv where libmpv is installed: KompozR's
  mpv draws its picture inside the window (OpenGL into dmabufs, else read back), and the player reads its state as on
  the phone. As there, Settings → Videos chooses the engine, and what KompozR's engine can't play goes to mpv. With no
  libmpv, what only mpv could play says so, with a button that hands it to the desktop's player.
- **The video editor** works as on the phone, where KompozR's transformer can export (an encoder of the system's
  GStreamer starts: VA-API, NVENC, x264…; HEVC, else H.264): its preview on mpv in the window, the edit saved beside
  its source at its time. Cuts the phone makes without re-encoding are exported again here. Whether it can is asked
  once, on a worker as Sergi starts (`platform::warm_up`).
- **Hidden albums** are locked by Sergi's own PIN (typed on the keyboard or the pad). Their files are encrypted where
  the system has a keyring (the Secret Service: GNOME Keyring, KWallet, KeePassXC; KompozR's secret store): as on the
  phone, the master key is sealed with a key of its own that the keyring keeps (`hidden albums` in Sergi's service),
  and with the recovery code. Neither the keyring's entry nor the vault's file opens anything alone; if the keyring
  loses it, the recovery code opens the files. A locked keyring shows its own prompt as encrypting is turned on or the
  albums are opened. `$SERGI_DEV_VAULT` turns on a development vault (its key sealed by nothing); a vault an older
  development run left (`~/.local/share/sergi/vault`) is still read.
- **Opening files.** The desktop entry offers Sergi in "Open with" for photos and videos (`mime_types` in
  `app/Cargo.toml`, several given at once as paths). A video plays; one photo is shown on its own, several are paged
  through; files that are all in the library open in its viewer instead. Sergi runs once: launched again while it
  runs, it hands its files to the running one, whose window comes to the front (KompozR's `single-instance`).
- **Packages.** `cargo xtask package linux --manifest-path app/Cargo.toml` in KompozR makes the .tar.gz, the
  AppImage, the Flatpak, the .deb, the .rpm and the AUR's PKGBUILD (the release workflow makes them all). ONNX
  Runtime is inside; libmpv and GStreamer come from the system.
- **Which libmpv.** Sergi's own copy, when a package carries one (`../lib/sergi/libmpv.so.2` beside the program), is
  built like Android's: no HEVC or VVC decoder of FFmpeg's own. Settings → Videos → "The system's libmpv" puts the
  system's first, for whoever installs mpv from their distribution to play those videos; it takes effect at the next
  start, since libmpv stays loaded (`plyg_mpv::library_order`, `player::choose_libmpv`). With no copy of its own,
  as now, the system's is the only one. The player's mpv is KompozR's, which loads the copy beside the program
  (`mpv/`) or the system's (`KOMPOZ_MPV_LIBRARY` names another); the setting only orders the thumbnails' libmpv.

**Still to do**
- libmpv inside the AppImage, built with no HEVC or VVC decoder (with it, VA-API's HEVC goes too: FFmpeg's VA-API
  decoding runs inside its own HEVC decoder); deb and AUR use the distribution's libmpv.

## Progress

**Done**
- Browsing, viewer, albums, pinned albums, places, memories, content search, opening from other apps.
- Video player on KompozR's own engine with libmpv as fallback, video labels, and the video editor's first two stages (parts with speed and volume, turn, mute,
  adjustments and filters, export).
- The photo editor with every tab above, the collage, full-size saving through KompozR.
- AI tools and their downloads.
- Konrul: fling and "send to device" (computers and, since Konrul API 4, phones), with progress; on Linux too, and
  another device's pictures looked through (API 5).
- Settings: the language; theme and system colours; columns and memories; hidden albums and a locked album with a lock, their files encrypted if wanted; saving quality and what Save does; the
  player's engine, gestures and subtitles; the device Konrul sends to. The app's own slider, centred tool cards, the app icon
  ([design/icon.svg](design/icon.svg)).
- Linux, parts 1–3: the library from the chosen folders, its index, thumbnails, favourites, Sergi's own trash and
  confirmations; a wide window with a sidebar, mouse and keyboard; video on KompozR's engine, hidden albums with
  Sergi's own PIN, and the AppImage.
- Linux, part 4: hidden albums encrypted through the keyring, mpv drawn in the window, the video editor; the user's
  own folders, folder watching, a trash on each internal disk, full screen, "Show in folder", "Open with" and a single
  instance, AVI and MPEG-TS lengths, the .deb, .rpm and AUR packages.

**Waiting on KompozR**
- KompozR's stage 20 (its libraries are features of `kompoz`: Sergi takes `material3`, `resources`, `coil`, `zoomable`, `media`, `media-codecs`, `filekit`, `authentication`, `wallpaper-color-scheme` and `pip`; on Linux
  also `secrets`, `mpv`, `folder-watch`, `storage-volumes` and `single-instance`), once it is released.
- The phone's video engine: in 0.4.0 its Kotlin side moved into the module that brings ExoPlayer, which Sergi doesn't
  take; KompozR is splitting it out.

**Next**
- Later: heavy AI work sent to the user's own computer.

**From the code review**
- Done: the PIN's salt from the system's random numbers (`getrandom`, as the vault does), not from std's hasher seeds;
  the vault's format tested against broken files (empty, cut short at many lengths, a bit changed anywhere in the start,
  impossible lengths); every test that reads the platform's environment checked to take the test lock (they all do).
- KompozR comes from its Git repository at a release tag (`git` + `tag = "v0.5.0"`, kompoz and kompoz-platform
  alike), not from a path on my disk; the repository's `.cargo/config.toml` (the `kompoz` alias, no incremental builds)
  keeps to it. A local KompozR goes through a `[patch."https://github.com/kasimtmc/KompozR"]` in my own
  `~/.cargo/config.toml`; with that patch on, Cargo writes the local crates into `Cargo.lock`, so that change is not
  committed.
- Done: the master key wiped from memory wherever it is copied (`Store`, running jobs, readers), not only when the
  area closes; and Argon2id for the PIN, old PINs moved to it as they are typed. A 4–8 digit PIN stays guessable
  offline whatever the KDF, so its real guard is the app's private folder and the waits between wrong tries. Both
  with RustCrypto's crates (`zeroize`, `argon2`) directly: KompozR leaves cryptography to apps and keeps only the key
  in the system's secret store. What Android's key store hands back passes through Java first; that copy is the
  runtime's to clear.

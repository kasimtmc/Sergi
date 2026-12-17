# libmpv on Android

Sergi's video player is libmpv (with FFmpeg). I build it for arm64-v8a with `scripts/build-libmpv-android.sh`, which
drives [mpv-android](https://github.com/mpv-android/mpv-android)'s build scripts. The `.so` files land in
`android/app/libs/arm64-v8a/` and aren't in git, so run the script once after cloning (about 5 minutes, ~3 GB in
`build-libmpv/`).

```bash
sudo pacman -S --needed meson nasm gperf     # once (plus autoconf, automake, libtool, pkg-config, a JDK)
MPV_ANDROID_COMMIT=1d3d90ab7c4f5f2e8939f90855b0ba56722851e3 scripts/build-libmpv-android.sh
```

The script leaves mpv-android's SDK step out (it would install packages into your SDK) and uses the NDK you already
have (29.0.14206865) in place of the one mpv-android pins (r30).

## Versions of my first build (2026-12-06)

| Part | Version |
|---|---|
| mpv-android (scripts) | 1d3d90ab7c4f5f2e8939f90855b0ba56722851e3 |
| mpv | 2a106158fb0ff3a2080dbb489c681fa5c2af488b |
| FFmpeg | n9.1 (74e4393595cf2b5857f0da925c4e0dd74ea306e5) |
| libplacebo | 7454763c2367bc177e4ce514e02eaa3d494cb30e |
| libass | 841c52561c39df6767e3948efa8e5307efb11f1f |
| dav1d | 1a368347e480004ee4b1edd38e4ac1cef509b5b9 |
| freetype2 | 37515cf56ba3349656049edbed89ffc6f6466f2d |
| others | mpv-android's `depinfo.sh` pins (mbedtls 3.6.8, harfbuzz 15.2.0, fribidi 1.0.18, libxml2 2.15.4, …) |

mpv, libplacebo, libass and dav1d are cloned at their newest commit by mpv-android's scripts; the table is what was
built. `build-libmpv/versions.txt` has the commits of the last build.

## No HEVC or VVC decoder of its own

The script builds FFmpeg with `--disable-decoder=hevc,vvc` (it changes mpv-android's `scripts/ffmpeg.sh` after taking it
back to the pinned one), and mpv-android's recipe already leaves every encoder out but PNG and MJPEG. HEVC is decoded
only by the phone, through MediaCodec (`hevc_mediacodec`): its hardware decoder, or Android's own software one where
there is none. So Sergi carries no HEVC decoder or encoder of its own and needs no HEVC patent licence; the video
editor's HEVC export is the phone's encoder too. mpv plays HEVC with `hwdec=mediacodec,mediacodec-copy`, and its
frame grab uses `mediacodec-copy` for HEVC alone. `crates/plyg-mpv/tests/android_build.rs` checks the built
`libavcodec.so`: no `ff_hevc_decoder` or `ff_vvc_decoder`, the MediaCodec HEVC one kept, no HEVC encoder.

VVC (H.266) is left out for the same reason. FFmpeg has no MediaCodec decoder for it, so mpv doesn't play a VVC video;
such videos are rare and play only where the phone decodes VVC itself (KompozR's engine). H.264 keeps FFmpeg's own decoder.

## License

FFmpeg is built with `--enable-gpl --enable-version3`, mpv with its GPL parts: the result is GPLv3-or-later, which
Sergi's license (GPL-3.0-or-later) takes.

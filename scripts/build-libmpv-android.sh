#!/usr/bin/env bash
# libmpv (with FFmpeg, GPLv3+) for Android arm64-v8a, built with mpv-android's build scripts. The .so files go to
# android/app/libs/arm64-v8a/ (not in git: run this again to get them), the headers to build-libmpv/include/.
# Needs: meson ninja nasm gperf autoconf automake libtool pkg-config, a JDK, the Android SDK at $ANDROID_SDK
# (default ~/Android/Sdk) with NDK $NDK_VERSION. See docs/libmpv.md.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=${WORK:-$ROOT/build-libmpv}
ANDROID_SDK=${ANDROID_SDK:-$HOME/Android/Sdk}
NDK_VERSION=${NDK_VERSION:-29.0.14206865}
# mpv-android's scripts at a fixed commit (pinned after the first build; empty: the newest).
MPV_ANDROID_COMMIT=${MPV_ANDROID_COMMIT:-}
OUT=$ROOT/android/app/libs/arm64-v8a

mkdir -p "$WORK"
cd "$WORK"
if [ ! -d mpv-android ]; then
    git clone https://github.com/mpv-android/mpv-android.git
fi
cd mpv-android
[ -n "$MPV_ANDROID_COMMIT" ] && git checkout -q "$MPV_ANDROID_COMMIT"
echo "mpv-android at $(git rev-parse HEAD)"
cd buildscripts

# The NDK already here instead of the one the scripts pin, and nothing installed into the SDK: their SDK step
# (include/download-sdk.sh) is left out; only what it does that the build needs is done here.
. ./include/depinfo.sh
mkdir -p sdk/bin
[ -e "sdk/android-ndk-$v_ndk" ] || ln -s "$ANDROID_SDK/ndk/$NDK_VERSION" "sdk/android-ndk-$v_ndk"
[ -e sdk/android-sdk-linux ] || ln -s "$ANDROID_SDK" sdk/android-sdk-linux
[ -x sdk/bin/gas-preprocessor.pl ] || {
    wget -q https://github.com/FFmpeg/gas-preprocessor/raw/master/gas-preprocessor.pl -O sdk/bin/gas-preprocessor.pl
    chmod +x sdk/bin/gas-preprocessor.pl
}

# No HEVC or VVC decoder of FFmpeg's own: HEVC is decoded only by the phone, through MediaCodec (hevc_mediacodec
# stays); VVC isn't played by mpv. Their encoders are already left out by the scripts. The recipe is taken back to
# mpv-android's before it is changed.
git checkout -q -- scripts/ffmpeg.sh
sed -i 's/--disable-{muxers,encoders,devices}/&\n\t--disable-decoder=hevc,vvc/' scripts/ffmpeg.sh
grep -q -- '--disable-decoder=hevc,vvc' scripts/ffmpeg.sh

# fontconfig fetched first: GitLab's archive named .tar.gz now comes bzip2-compressed, and the scripts unpack it as
# gzip from a pipe. Saved to a file, tar tells the compression itself; the scripts skip a folder already there.
mkdir -p deps
if [ ! -d deps/fontconfig ]; then
    wget -q "https://gitlab.freedesktop.org/fontconfig/fontconfig/-/archive/$v_fontconfig/fontconfig-$v_fontconfig.tar.gz" \
        -O deps/fontconfig.tar
    mkdir deps/fontconfig
    tar -xf deps/fontconfig.tar -C deps/fontconfig --strip-components=1
    rm deps/fontconfig.tar
fi

# (IN_CI: FFmpeg at the release tag the scripts test with, v_ci_ffmpeg, not its newest commit)
IN_CI=1 ./include/download-deps.sh
./buildall.sh --arch arm64 mpv

PREFIX=$PWD/prefix/arm64
mkdir -p "$OUT" "$WORK/include"
cp -L "$PREFIX"/lib/libmpv.so "$PREFIX"/lib/libav*.so "$PREFIX"/lib/libsw*.so "$OUT"/
cp -L "$PREFIX"/lib/libpostproc.so "$OUT"/ 2>/dev/null || true
# libmpv is C++ in part (libplacebo): the NDK's C++ runtime goes with it.
cp "$ANDROID_SDK"/ndk/"$NDK_VERSION"/toolchains/llvm/prebuilt/*/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so "$OUT"/
cp -r "$PREFIX"/include/mpv "$WORK/include/"
for d in deps/*/; do
    [ -d "$d/.git" ] && echo "$(basename "$d") $(git -C "$d" rev-parse HEAD)"
done > "$WORK/versions.txt"
echo "done: $(ls "$OUT")"

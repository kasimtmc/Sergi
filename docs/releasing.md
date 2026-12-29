# Releasing

Releases are built by the [Release workflow](../.github/workflows/release.yml) on GitHub Actions. A version tag publishes
the release with every file: the latest release, or a pre-release when the version has a suffix (`0.2.0-beta.1`).

| Job | Runs on | Makes |
|---|---|---|
| `android` | Ubuntu 24.04 | `sergi-<v>-android-arm64.apk` (libmpv and FFmpeg made first by `scripts/build-libmpv-android.sh`, cached) |
| `linux` | Ubuntu 24.04 | `sergi-<v>-linux-x86_64` `.tar.gz`, `.AppImage`, `.flatpak`, `.deb`, `.rpm`, and `sergi-<v>-PKGBUILD` |
| `arch` | Arch Linux (container) | `sergi-bin-<v>-1-x86_64.pkg.tar.zst` (for `pacman -U`), made by `makepkg` from the AUR's PKGBUILD and the `.tar.gz` |
| `release` | Ubuntu 24.04 | the release with the files and `SHA256SUMS` |

The Linux files are made by KompozR's packager (`cargo xtask package linux`, which runs the `kompoz` tool KompozR pins;
`cargo xtask tool install` installs it) at the tag `KOMPOZR_PACKAGER` names in the workflow; the app builds with the KompozR its `Cargo.toml` names. It runs on Ubuntu 24.04 because ONNX Runtime's
prebuilt library, linked into the program, wants glibc 2.38: the packages run on glibc 2.39 and newer (Ubuntu 24.04,
Debian 13, Fedora 40 and later, Arch); the Flatpak brings its own. libmpv isn't shipped on Linux (`mpv = false` in
`[package.metadata.kompoz]`): it would bring FFmpeg's own HEVC and VVC decoders.

## Steps

1. Put the new version in `VERSION` and `Cargo.toml` (`[workspace.package] version`). Android's `versionCode`
   follows from it (0.1.0 → 100).
2. Write the release notes in `docs/releases/v<version>.md`.
3. Commit, then tag and push the tag:

   ```bash
   git tag v0.1.0 && git push origin v0.1.0
   ```

4. When the workflow is done, the release is on the Releases page.
5. The AUR: `sergi-<v>-PKGBUILD` (its source the release's .tar.gz) goes to the `sergi-bin` package's repository on
   the AUR as `PKGBUILD`, with `makepkg --printsrcinfo > .SRCINFO`.

Running the workflow by hand (Actions → Release → Run workflow) builds the files as artifacts without a release.

## Android signing

The APK is signed with Konrul's key: the plyGround apps share it, since Konrul grants its API's permission by
signature ([konrul-contract.md](konrul-contract.md)). The workflow takes it from the repository's secrets
(Settings → Secrets and variables → Actions), the same values as Konrul's:

- `ANDROID_KEYSTORE_BASE64`: `base64 -w0` of the .jks
- `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`

Without them the APK is unsigned (and the workflow warns). Locally, debug and release builds are signed with the
same key: from `SERGI_KEYSTORE` (the .jks's path), `SERGI_KEYSTORE_PASSWORD`, `SERGI_KEY_ALIAS` and
`SERGI_KEY_PASSWORD`, else from `~/.android-keys/plyground.properties` (`storeFile`, `storePassword`, `keyAlias`,
`keyPassword`; kept on the machine, in no repository), the file every plyGround app reads. With neither, debug builds
take Android's debug key.

An APK signed with another key can't update an installed one (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`): the installed
one has to be uninstalled first, and its data goes with it.

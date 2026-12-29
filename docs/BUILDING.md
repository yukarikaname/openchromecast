# Building

## Desktop

Install stable Rust and, on Linux, the GTK/AppIndicator development packages used by the tray. Install mpv
for the default player; VLC is optional.

```bash
cargo build --release

# Desktop with the tray
cargo run --release -- --friendly-name "Living Room TV"

# Headless, without a player
cargo run --release -- --player none --no-tray -v

# Checks
cargo fmt --all -- --check
cargo clippy --all-targets
cargo test
```

The release workflow produces Windows ZIPs, a macOS `.app` ZIP, and Linux `.deb`/`.rpm` packages.
`scripts/package-macos.sh` and `scripts/bundle-mpv-macos.sh` handle the macOS bundle and its portable mpv.
Linux package metadata is in `packaging/nfpm.yaml`; package filenames use
`openchromecast-linux-{x86_64,arm64}.{deb,rpm}`.

## Android

The Android app links the same Rust crate as `libopenchromecast.so`. Install the Android SDK/NDK and the
Rust Android targets, then run:

```bash
android/build-rust.sh
cd android
./gradlew :app:assembleDebug :app:testDebugUnitTest :app:lintDebug
```

For a signed release APK and AAB, put the upload-key properties in `android/keystore.properties` and run:

```bash
android/release.sh
```

The APK supports arm64-v8a, armeabi-v7a and x86_64. The Android package is
`io.github.yukarikaname.openchromecast`; its store display name is **OpenCast Receiver**.

`android/publish.py` uploads an AAB, store text and images through Google Play's API. See
[packaging/README.md](../android/packaging/README.md) for credentials, image regeneration and publishing.

## crates.io

A tag publishes the crate after the GitHub release, using [Trusted Publishing](https://crates.io/docs/trusted-publishing):
the workflow exchanges its OIDC identity for a 30-minute token, so the repository stores no registry
secret. crates.io has to know the workflow, so its crate settings need one entry:

| Field | Value |
|---|---|
| Repository | `yukarikaname/openchromecast` |
| Workflow filename | `release.yml` |
| Environment | `crates-io` |

A version that is already on the registry is skipped, so a tag cut for the binaries alone still works.
To publish by hand instead, `cargo publish --locked` after `cargo login` does the same job.

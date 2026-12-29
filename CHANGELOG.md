# Changelog

## [Unreleased]

### Added

- **Android log export.** Android's Rust receiver logs now go to a file beside the Kotlin logs instead of
  being dropped without a subscriber. The "This device" card has an **Export log** action that shares the
  combined log through the system chooser, and issue templates ask for it with the sender version.
  The log starts with the app and Android versions and the device model; the Rust receiver records its
  version, OS and architecture on desktop too. Android debug builds log protocol and TLS debug details to
  the exported file; release builds log info only. Sender CLI commands log to the console instead of
  truncating the running receiver's log file.

Android is versionCode 6 / versionName 1.3.1.

### Added

- **Android builds for armeabi-v7a.** The APK now carries a 32-bit ARM ABI alongside arm64-v8a and
  x86_64, for the 32-bit phones, TVs and projectors that asked for one (issues #4, #6). Devices must run
  Android 8 or newer — the app's minSdk — so very old ARMv7 devices still cannot install it. Verified
  end-to-end on a Pixel 7 Pro running in 32-bit mode: discovery, TLS, playback and every media command.
- **THIRD_PARTY.md and licenses/.** The release packages bundle an unmodified mpv build, which is
  GPL-2.0 (the official Windows player build) or GPL-or-LGPL (the Homebrew bottle, which does not pin
  the variant). The packages now carry the license texts and a notices file recording the bundled mpv
  version beside the player, as GPL/LGPL distribution requires. The notices also attribute the Chromium
  Cast protocol code this project's protocol layer was read against (BSD-3-Clause) and the Android
  Studio template files the Android theme derives from (Apache-2.0).

### Changed

- The README installation table lists the Android APK, and its license section covers both bundled-mpv
  platforms instead of Windows alone.

## [1.3.0](https://github.com/yukarikaname/openchromecast/releases/tag/v1.3.0) — 2026-12-24

Android is versionCode 5 / versionName 1.3.0.

Thanks to @trueseat for the Android camera playback and receiver fixes (#3).

### Added

- **Open when casting** (Android): with the "appear on top" permission, a cast with a picture brings the
  window up from the background, turns the screen on, and gives it back when it ends. Off until the owner
  allows it.
- The Android window says what a stream holds, or why it is not playing, and the notification opens it.

### Fixed

- The Android receiver keeps one Cast id between starts. A new one each time made Home Assistant list the
  same device again on every start.
- HLS casts, which is how Home Assistant sends a camera, no longer crash the Android receiver, and show their
  picture: the stream's own tracks decide, not the sender's content type or the playlist's `CODECS` line.
- A cast without a title is no longer called "null".
- An HLS cast on Android reconnects at the live edge after a dropped connection or a segment the server no
  longer has, instead of ending. A camera that stopped sending is waited for, not replayed, and the window
  says why when it does not come back.
- The Android screen stays on for a whole cast, also while a stream is loaded again.
- A live cast on Android reports how long it has been playing, and no length. Its time used to stand still.

## [1.2.1](https://github.com/yukarikaname/openchromecast/releases/tag/v1.2.1) — 2026-12-18

The first release whose desktop and Android binaries carry the sender CLI and the continue-after-sender
change; 1.2.0 was a crates.io-only publish of the same code. Android is versionCode 4 / versionName 1.2.1.

### Changed

- The crate is published from CI on a tag through crates.io Trusted Publishing (OIDC), with no registry
  token stored in the repository. A version already on the registry is skipped.

### Fixed

- Use crates.io category slugs that exist: `multimedia::streaming` is not one, so the registry rejected the
  first 1.2.0 upload. The crate now lists multimedia, network-programming and command-line-utilities.

## [1.2.0] — 2026-12-18

### Added

- **Cast sender CLI.** `openchromecast discover` lists receivers, `send <url>` launches the default media
  receiver and loads a URL, and `control play|pause|seek|stop|status` drives what is playing. A sender needs
  no Google identity, so this works against a real Chromecast as well as against this receiver, and a cast no
  longer needs a Google app at either end.
- Package metadata for crates.io: repository, homepage, readme and a docs.rs target that does not need GTK.

### Changed

- **Playback continues after the last sender disconnects**, on desktop and Android. A cast outlives its
  sender, exactly as on a real Chromecast: closing the sending app does not stop the TV. The one-shot CLI
  sender relies on this, since it would otherwise kill its own cast on exit. An explicit STOP, or the media
  ending, is still what stops playback.
- A control command now prints the state *after* it was applied, not the status packet that preceded it.

## [1.1.1](https://github.com/yukarikaname/openchromecast/releases/tag/v1.1.1) — 2026-12-16

A patch release for two bugs that made the receiver invisible to senders. Android is versionCode 3 /
versionName 1.1.1 on the Play internal testing track; 1.1.0 shipped with a TLS certificate lifetime Play
services refuses, so the Android receiver could not be connected to at all.

### Fixed

- Answer mDNS on every interface with that interface's own address. A machine with a VPN, a hotspot or Docker
  running advertised whichever address the resolver returned first, so senders on the LAN never dialed the
  receiver. The advertisement is IPv4 only: the extra link-local AAAA set was noise a sender had to sort
  through before it could connect.
- Cap the TLS certificate at one day. Play services drops a cast connection whose certificate has more than two
  days of remaining lifetime, and reports it only as "no devices on this network", which is why Android senders
  discovered the receiver but never connected.

## [1.1.0](https://github.com/yukarikaname/openchromecast/releases/tag/v1.1.0) — 2026-12-16

### Highlights

- **Android receiver.** OpenCast Receiver plays Cast media through ExoPlayer, with phone and television layouts,
  a foreground service, and signed APK/AAB builds.
- **Start with OS.** Android persists the boot choice, defaulting off on phones and on for televisions. Boot
  starts the network receiver as `connectedDevice`; `mediaPlayback` is added only when media arrives.
- **System playback controls.** ExoPlayer backs Android's MediaSession, notification transport controls and seek
  bar. Playback position and duration are reported once a second while playing; idle and ended casts no longer
  show a media-style notification.
- **Receiver naming on both platforms.** Desktop adds a native tray input dialog; Android adds a rename dialog in
  This device. Names persist, blank restores the platform default, and changing a running receiver restarts it.
  An explicit desktop `--friendly-name` still overrides the saved GUI setting for that launch.
- **Cast protocol compatibility.** SEEK now honors the official Android sender SDK's `PLAYBACK_START` and
  `PLAYBACK_PAUSE` resume states. `MediaInfo.metadata` is preserved, and `currentItemId`, `repeatMode` and
  `shuffle` are emitted in the `MEDIA_STATUS` fields the official SDK parses.

### Fixed

- Keep a paused mpv track paused after a seek restart instead of reporting `PLAYING` while mpv is actually paused.
- Start every new load in `BUFFERING`, including a load that replaces a paused track.
- Unregister the old mDNS service on shutdown so renaming does not leave both receiver names in the Cast picker.
- Keep the Android window's device name in sync with the service and saved preference.
- Remove media-style notification controls when no media is active or playback has ended.

### Packaging and documentation

- Add `openchromecast-android.apk` to GitHub Releases. The AAB remains a separate Play upload artifact.
- Use `openchromecast-linux-{x86_64,arm64}.{deb,rpm}` for future Linux assets while preserving each format's
  internal version and architecture metadata.
- Rework the README around installation, tray usage, compatibility and troubleshooting; add CI/release badges,
  a build guide, and a troubleshooting guide.
- Android is also available as versionCode 2 / versionName 1.1.0 on the Play **internal testing** track.

### Known limitations

- Stock YouTube and Google Home still require credentials issued to a real Chromecast by Google's Cast CA.
- Screen/tab mirroring and DRM are out of scope; this is a flinging receiver for HTTP(S) media.
- Desktop H.264 video and Android audio are verified. Android video still needs a real-device test because the
  emulator decoder fails.
- Full Cast queue semantics are not verified; consecutive casts are only chained as a convenience.

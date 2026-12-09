# openchromecast

A Chromecast (Google Cast) **receiver** in Rust: a device on your network that shows up in a phone's cast
picker and plays what the phone hands it. It runs on a PC, playing through mpv or VLC, and on Android,
playing through ExoPlayer, where it ships as **OpenCast Receiver**.

It is a *flinging* receiver: a sender sends a `contentId` URL and this fetches and plays that URL. Screen and
tab mirroring is Cast Streaming, a different protocol with an RTP pipeline — [Open Screen](https://chromium.googlesource.com/openscreen)'s
`standalone_receiver` does that. The only thing the two share is the control channel.

## Status

| Area | State |
|---|---|
| mDNS discovery (`_googlecast._tcp.local`) | implemented |
| Cast V2 TLS transport and framing | implemented |
| Device auth handshake (`...tp.deviceauth`, RSA) | implemented, verified |
| Receiver control (`GET_STATUS`/`LAUNCH`/`STOP`/`SET_VOLUME`) | verified end to end |
| Flinging media (`LOAD`/`PLAY`/`PAUSE`/`SEEK`/`STOP`/`GET_STATUS`) | verified end to end |
| Desktop playback (mpv, VLC) | verified |
| Android playback (ExoPlayer) | audio verified; video needs a device |
| Android app: window, foreground service, media session | verified on API 37 and android-36 TV emulators |
| Android TV (leanback launcher, D-pad, auto-start) | verified on the android-36 TV emulator |
| Queue commands (`QUEUE_*`) | implemented; no sender has ever sent one — see below |
| YouTube namespace (`...youtube.mdx`) | minimal |
| Stock Google apps (YouTube, Google Home) | rejected — see below |
| Screen/tab mirroring | out of scope |

The protocol path (discovery → status → launch → load → play/pause/seek → stop) is exercised against a real
Cast SDK client by `tools/test/pychromecast_probe.py`.

### What is not verified

- **Video on Android.** The emulator's decoder fails in `queueInputBuffer` for both VP9 and H.264, so the
  player has never been given a video track there. Audio, status, seeking and the notification are verified.
- **Desktop video** was implemented but no sender we tried actually delivered a video track: VLC for Android
  casts through a `chromecast{no-video}` sout chain and labels everything `audio/x-matroska`.
- **Queues.** The `QUEUE_*` handlers match Google's own sender SDK message shapes, and no tested sender ever
  sent one — VLC sends only `LOAD`, `GET_STATUS` and `STOP`. Consecutive casts are chained into a queue so
  next/previous can walk back through the session, which is a heuristic, not Cast semantics.
- **DRM.** Playback is whatever the platform decodes. Content that needs a certified device (Widevine L1)
  does not play.

### Stock Google apps need a real device certificate

Real Chromecasts carry a certificate from Google's Cast CA, and the Android Cast SDK checks the chain against
anchors only Google has, so the unmodified YouTube app and Google Home reject this receiver at auth time.
`--cert` / `--key` accept the credentials of a real device (see `docs/adb-testing.md`). Everything else in
the protocol works with a self-signed certificate.

## Build and run

```bash
cargo build --release

# desktop, with mpv installed
cargo run --release -- --friendly-name "Living Room TV"

# protocol work, no player
cargo run --release -- --player none -v
```

| Option | Meaning |
|---|---|
| `--friendly-name` | name in the cast picker (mDNS `fn`) |
| `--model` | advertised model (mDNS `md`) |
| `--device-id` | advertised 128-bit id (mDNS `id`) |
| `--port` | Cast V2 TLS port, default 8009 |
| `--player` | `mpv` (default), `vlc`, or `none` |
| `--mpv` / `--vlc` | player executable, auto-detected |
| `--cert` / `--key` | credentials of a real device (PEM) |
| `--no-tray` | headless, no tray icon |
| `-v` / `-vv` | more logging |

The desktop build has a tray icon: start with the system, and exit. On Windows a release build has no console
window — redirect output to get logs.

Prebuilt desktop artifacts are on the releases page: a Windows zip bundling a portable mpv, a macOS `.app`,
and `.deb` / `.rpm` packages that declare mpv as a dependency.

## The Android app

The protocol half is the same crate, built as a `cdylib` that the service starts over JNI — a cast is not
reimplemented per platform. What is Android's own: an activity and a foreground service, a Compose status
window, an ExoPlayer behind the same command channel the desktop player speaks, and a `MediaSession` with a
`MediaStyle` notification so the system's transport controls work.

```bash
android/build-rust.sh              # the NDK builds libopenchromecast.so for arm64 and x86_64
cd android && ./gradlew :app:assembleDebug
android/release.sh                 # debug APK, signed release APK, bundle; verifies the signature
```

The app starts as a receiver when it is installed on a television (`FEATURE_LEANBACK`), turns its one control
into a focusable button, and shows the state of what is playing. The same APK installs on a phone, where the
receiver is a switch.

`android/publish.py` sends the bundle to Play: an edit, the bundle, the listing text from
`android/packaging/`, a track, a commit. It needs a service account with release permission, and the app
must exist in the console first. `android/packaging/README.md` says how the store images are rendered.

## Architecture

```
   sender ── mDNS browse ──▶ _googlecast._tcp.local
          ── TLS :8009 ────▶ deviceauth ─▶ CONNECT ─▶ LAUNCH ─▶ LOAD {contentId}
                                                                     │
                          MEDIA_STATUS (live) ◀── state ── player ◀───┘
                                                          │
                                    mpv / VLC (desktop) ──┴── ExoPlayer (Android)
```

- `src/server.rs` — rustls, 4-byte length-prefixed protobuf framing, namespace dispatch, reader/writer split
  so background tasks push live updates.
- `src/crypto.rs` — the RSA key and short-lived certificate, used for TLS and for the device-auth signature.
- `src/receiver.rs`, `src/media.rs`, `src/youtube.rs` — namespace handlers.
- `src/state.rs` — the one snapshot of what is playing; the window, the notification and the status replies
  all read it.
- `src/player/` — an actor per platform: `mpv.rs` and `vlc.rs` over JSON IPC, `android.rs` over a command
  channel into Kotlin.
- `src/android.rs` — the JNI surface the app calls.
- `src/tray.rs` — the desktop tray icon, and the icon itself, drawn as distances so every size and platform
  is the same shape.

## Docs

- `docs/protocol.md` — namespaces, message flows, TXT records.
- `docs/reverse-engineering.md` — what was reverse-engineered and what is still open.
- `docs/adb-testing.md` — capturing real device traffic, extracting device credentials.

`cargo run --bin cast-sniff -- --listen 0.0.0.0:8009 --target 192.168.1.50:8009 --out ./capture` is a
passive proxy for checking the hand-written protobuf against a real device.

## License

MIT. The bundled Windows mpv is GPL and ships as a separate component with its own license.

## Sponsor

The receiver stays MIT and free. If it earned a place on your network:

    ETH 0x0280Edd67D8E6Bc74afC2a8F54c1F40390df6997
    BTC bc1qg4l2p2zjqe9mzyfdwhh9zhnze0frmyxxx7a2vq

# OpenChromecast

[![CI](https://github.com/yukarikaname/openchromecast/actions/workflows/ci.yml/badge.svg)](https://github.com/yukarikaname/openchromecast/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/yukarikaname/openchromecast?display_name=tag)](https://github.com/yukarikaname/openchromecast/releases/latest)

A free, MIT-licensed **Google Cast receiver and sender** for Windows, macOS, Linux and Android. A phone or
another sender flings a media URL to the receiver, which plays it with mpv, VLC or ExoPlayer — and the same
binary can be the sender, so a cast needs no Google app at either end.

It is a media receiver, **not a screen-mirroring app**. Cast tab/screen mirroring uses a different RTP protocol;
see [Open Screen](https://chromium.googlesource.com/openscreen) for that.

## Installation

Download the latest build from [**GitHub Releases**](https://github.com/yukarikaname/openchromecast/releases/latest).

| Platform | Download | Playback |
|---|---|---|
| Windows | `windows-x86_64.zip` for Intel/AMD, `windows-arm64.zip` for Windows on ARM | mpv is bundled |
| macOS | `macos-arm64.app.zip` for Apple Silicon | mpv is bundled when available |
| Linux | `.deb` or `.rpm`, in x86_64 and arm64 variants | mpv is a dependency; VLC is recommended as an alternative |
| Android | `openchromecast-android.apk` in arm64-v8a, armeabi-v7a and x86_64 | ExoPlayer, the device's own codecs |

On Windows and macOS, unpack the archive and start OpenChromecast. On Linux, install the package with your
package manager. The app lives in the **system tray**, not in a terminal window. On Android, install the APK
and turn on **Receiver**; the phone then appears in Cast senders on the same network.

Right-click the tray icon to:

- choose **Receiver name…** — the name shown in the Cast picker; an empty name restores the computer name;
- toggle **Start with system**;
- exit the receiver.

Changing the name saves it and restarts the receiver, disconnecting any active cast. A command-line
`--friendly-name` takes precedence for that launch and disables the menu editor.

For building the Android app from source, or for an AAB, see [Building](docs/BUILDING.md#android). The Android
interface provides the same receiver-name choice and a **Start with OS** switch. That switch defaults off on
phones and on for televisions.

## Sending as well as receiving

The desktop binary doubles as a Cast sender:

```sh
openchromecast discover
openchromecast send http://192.168.1.10:8000/movie.mp4 --to "Living Room" --title "Movie"
openchromecast control pause
openchromecast control play
openchromecast control seek --position 300
openchromecast control stop
```

`--to` takes a friendly-name substring or an IP address, and is optional while exactly one receiver is
visible. `send` launches the receiver's default media app and loads the URL; the URL has to be reachable
from the *receiver*, not just from this machine.

A sender needs no Google identity — device auth is the receiver proving itself to the sender — so this
works against a real Chromecast as well as against this receiver. Playback continues after the sender
exits, as it does on a real Chromecast; `control stop` is what ends it.

## FAQ — please read!

> [!NOTE]
> **What can I cast?**
>
> The receiver plays ordinary HTTP(S) media URLs. Local video and audio, pause, resume, seeking and live
> progress have been tested with pychromecast. VLC audio is also tested. The sender and receiver must be on
> the same LAN, and the receiver must be able to fetch the URL itself.

> [!TIP]
> **The receiver does not appear in the Cast picker**
>
> 1. Check that it is running and that both devices are on the same network, not on isolated guest/VPN networks.
> 2. Allow OpenChromecast through the host firewall. Discovery uses mDNS; Cast connects over TCP port 8009.
> 3. On macOS, allow **System Settings → Privacy & Security → Local Network**. On Android, keep Wi-Fi enabled.
> 4. Restart the receiver after changing its name. See [Troubleshooting](docs/TROUBLESHOOTING.md).

> [!IMPORTANT]
> **YouTube or Google Home rejects the receiver**
>
> Stock apps verify a device identity chain, not just the short-lived TLS server certificate. The Cast root
> certificates are public, but their CA private keys and each real device's RSA private key are not. A root
> certificate alone cannot authenticate a receiver. `--cert` / `--key` accept a real device certificate chain
> and matching key; see [docs/adb-testing.md](docs/adb-testing.md). VLC and pychromecast skip this check.
>
> A Chrome you control can use `--cast-developer-certificate-path` for development. Android TV apps can use
> Google's official Cast Connect library. Neither makes the stock mobile apps trust an arbitrary self-signed
> certificate on a PC.

> [!NOTE]
> **Is video supported?**
>
> Desktop H.264 video through mpv is verified. Android audio, seeking and system media controls are verified;
> Android video still needs a real-device test because the emulator decoder fails. DRM-protected content is
> outside what an uncertified receiver can promise to play.

> [!IMPORTANT]
> **Why does Windows Defender or the firewall warn me?**
>
> Current desktop builds may be unsigned. Download only from the official Releases page, or
> [build it yourself](docs/BUILDING.md). If Windows Firewall asks, allow the app on your trusted private network;
> a receiver that cannot accept LAN connections cannot work.

<details>
<summary><strong>Compatibility and verification status</strong></summary>

<br>

| Area | State |
|---|---|
| mDNS discovery and Cast V2 TLS/device auth | implemented, verified |
| Receiver control (`GET_STATUS`/`LAUNCH`/`STOP`/`SET_VOLUME`) | verified end to end |
| Media (`LOAD`/`PLAY`/`PAUSE`/`SEEK`/`STOP`/`GET_STATUS`) | verified end to end |
| Desktop playback | mpv audio and H.264 video verified; VLC audio verified |
| Android playback (ExoPlayer) | audio verified; video needs a real device |
| Android window, foreground service and media session | verified on an API 37 emulator |
| Android TV (leanback launcher, D-pad) | verified on an Android 36 TV emulator |
| Queue commands | implemented; no tested sender has sent a full queue |
| YouTube namespace | minimal |
| Stock YouTube and Google Home | require a real device certificate |
| Screen/tab mirroring and DRM | out of scope |

Consecutive casts are chained into a queue so next/previous can walk through them. That is a convenience,
not full Cast queue semantics.

</details>

<details>
<summary><strong>Advanced configuration</strong></summary>

<br>

| Option | Meaning |
|---|---|
| `--friendly-name` | one-off Cast picker name; overrides the saved GUI name |
| `--port` | Cast V2 TLS port, default 8009 |
| `--player` | `mpv` (default), `vlc`, or `none` |
| `--mpv` / `--vlc` | explicit player executable |
| `--cert` / `--key` | real-device PEM credentials for apps that verify the Cast CA |
| `--no-tray` | headless operation |
| `-v` / `-vv` | more logging |

The desktop name is stored as `settings.json` under the platform configuration directory:
`~/.config/openchromecast` on Linux, `~/Library/Application Support/openchromecast` on macOS, and
`%APPDATA%\openchromecast` on Windows. Android stores it in its private app preferences.

</details>

<details>
<summary><strong>Build from source and architecture</strong></summary>

<br>

See [docs/BUILDING.md](docs/BUILDING.md) for desktop, Android, signing and Play packaging commands.

```
   sender ── mDNS browse ──▶ _googlecast._tcp.local
          ── TLS :8009 ────▶ deviceauth ─▶ CONNECT ─▶ LAUNCH ─▶ LOAD {contentId}
                                                                     │
                          MEDIA_STATUS (live) ◀── state ── player ◀───┘
                                                          │
                                    mpv / VLC (desktop) ──┴── ExoPlayer (Android)
```

- `src/server.rs` — rustls, length-prefixed protobuf framing and namespace dispatch.
- `src/crypto.rs` — the RSA key and certificate used for TLS and device auth.
- `src/receiver.rs`, `src/media.rs`, `src/youtube.rs` — namespace handlers.
- `src/player/` — mpv/VLC IPC and the Android ExoPlayer bridge behind one actor interface.
- `src/android.rs` — the JNI surface used by the Android service.
- `src/tray.rs`, `src/icon.rs`, `src/settings.rs` — tray lifecycle, icon rendering and desktop settings.

Protocol work can run without a player:

```bash
cargo run --release -- --player none -v
```

</details>

## Documentation

- [Building and packaging](docs/BUILDING.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Protocol notes](docs/protocol.md)
- [Reverse engineering](docs/reverse-engineering.md)
- [Real-device and adb testing](docs/adb-testing.md)
- [Android release packaging](android/packaging/README.md)

`cargo run --bin cast-sniff -- --listen 0.0.0.0:8009 --target 192.168.1.50:8009 --out ./capture` is a
passive proxy for comparing the hand-written protobuf with a real device.

## Reporting issues

Please use the issue forms. Include your operating system, sender app and its version, receiver version, and
the receiver log (Android: **Export log** in the app; desktop: `openchromecast.log` in the temporary
directory). On Android, debug builds include protocol and TLS details in that log. Please do not attach
private Cast device certificates. Build/packaging issues belong here; protocol reports should say whether
the same sender works with a real Chromecast.

## License

MIT. The Windows and macOS packages bundle an unmodified mpv build, which is GPL (Windows) or
GPL-or-LGPL (macOS); mpv runs as a separate process and no mpv code is linked into this project, so its
license does not apply to OpenChromecast itself. The license texts and the full notices — including the
Chromium (BSD-3) and AOSP (Apache-2.0) references — are in
[THIRD_PARTY.md](THIRD_PARTY.md) and [licenses/](licenses/).

## Sponsor

The receiver stays MIT and free. If it earned a place on your network:

    ETH 0x0280Edd67D8E6Bc74afC2a8F54c1F40390df6997
    BTC bc1qg4l2p2zjqe9mzyfdwhh9zhnze0frmyxxx7a2vq

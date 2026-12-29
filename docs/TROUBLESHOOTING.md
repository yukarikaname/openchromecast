# Troubleshooting

## The receiver is not in the Cast picker

- Keep the sender and receiver on the same LAN. Guest Wi-Fi, AP isolation and many VPNs block mDNS or peer
  connections.
- Check that the receiver is actually running. On desktop, use the tray menu. On Android, turn on **Receiver**;
  **Start with OS** only controls the next boot.
- Allow the app through the host firewall. Discovery uses mDNS (UDP 5353) and the Cast channel listens on TCP
  8009 by default.
- On macOS, enable **System Settings → Privacy & Security → Local Network** for OpenChromecast, then restart it.
- On Android, keep Wi-Fi enabled. The app holds a multicast lock while advertising.
- If two receivers have the same name, use **Receiver name…** on desktop or **This device → Rename** on Android,
  then retry discovery.

## A sender connects but nothing plays

This is a *flinging* receiver: the sender supplies a URL and the receiver fetches it. A URL reachable only on
the phone is not enough. Test an ordinary HTTP MP4/AAC or M4A file on the LAN before trying an app-specific
stream. `file:`, `data:` and bare local paths are deliberately rejected.

Desktop H.264/AAC through mpv is verified. Other codecs depend on the installed player. Android uses whatever
ExoPlayer and the device codecs support. Emulator video decoders are known to fail; use a real Android device
for video testing. DRM is not bypassed.

## YouTube or Google Home refuses the connection

Stock Google Cast SDK apps (YouTube, Spotify, Chrome) verify a Cast device identity chain with client-auth
usage. The root certificates are public, but a root certificate alone has no device private key and is not a
usable identity. Use VLC or `tools/test/pychromecast_probe.py` for protocol testing. Real-device credentials
and the complete certificate chain can be supplied with `--cert` and `--key`; see [adb-testing.md](adb-testing.md).

VLC for Android is a working third-party sender: it discovers the receiver over mDNS, connects, loads the
media URL and drives playback. If it discovers but cannot connect, check the TLS certificate lifetime of the
receiver — Play services rejects a peer certificate with more than two days of remaining lifetime.

For a sender you control, Chrome's `--cast-developer-certificate-path` can trust a development root. On Android
TV, Google's Cast Connect library is the supported alternative. Neither option changes the stock mobile apps'
trust policy.

## Playback controls or progress look wrong

The receiver reports `currentTime`, `duration`, `playerState` and `supportedMediaCommands`. Official Cast
senders estimate progress between status packets, so a progress bar need not receive an update every frame.
Pause and seek should still change promptly. On Android, system controls read the ExoPlayer-backed MediaSession;
a seek bar requires a known duration and `ACTION_SEEK_TO`.

## Where the logs are

Desktop runs without a terminal write `openchromecast.log` and `openchromecast-mpv.log` in the platform
temporary directory (`/tmp`, `$TMPDIR` on macOS, `%TEMP%` on Windows). For a verbose desktop log, launch
with `RUST_LOG=debug` so the file carries protocol and TLS details, or run headless from a terminal with
`openchromecast --no-tray -vv` and keep its output.

On Android, open the app and tap **Export log** in the "This device" card to share or save
`openchromecast.log` from the app's files directory. It carries both the Kotlin and the Rust receiver log;
debug builds include protocol and TLS debug details, release builds log info only. `adb logcat -s
OpenChromecast` still works when adb is available, but the exported file is the complete one.

Include the relevant log, sender app and its version, receiver version, operating system and media type in
an issue. Remove credentials and other private material first.

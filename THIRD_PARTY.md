# Third-party components

OpenChromecast itself is MIT (see [LICENSE](LICENSE)). This file records the other
licenses that apply to what the release packages carry and to the parts of the
repository that derive from somebody else's work. The full license texts are in
[licenses/](licenses/).

## mpv — bundled with the Windows and macOS packages

The Windows and macOS releases bundle an unmodified mpv build so users do not have
to install a player themselves:

- **Windows**: the official mpv project release, fetched through winget
  (`mpv-player.mpv-CI.MSVC`). The mpv project builds its player as the **GPL**
  variant — the LGPL variant exists only for the libmpv library, not the player —
  so the bundled player is covered by [GPL-2.0](licenses/GPL-2.0.txt).
- **macOS**: the Homebrew mpv bottle, fetched at build time. The Homebrew formula
  declares `GPL-2.0-or-later` **or** `LGPL-2.1-or-later` and does not pin which one
  a bottle is, so both texts are carried: [GPL-2.0](licenses/GPL-2.0.txt) and
  [LGPL-2.1](licenses/LGPL-2.1.txt).

Each package also carries a notices file beside the bundled player recording the
mpv version it contains.

mpv is a **separate program**: OpenChromecast starts it as a subprocess and talks
to it over an IPC socket. No mpv code is linked into the OpenChromecast binary, so
this project's MIT license is unaffected by mpv's license. The bundled binaries are
unmodified upstream builds; mpv's source is <https://github.com/mpv-player/mpv>,
and the version each release bundled is the current one at build time, recorded in
the package's notices file.

## Chromium / Open Screen — protocol reference (BSD-3-Clause)

The Google Cast V2 wire protocol is described by the Chromium project's
open-source code: `cast_channel.proto`, `cast_auth_util.cc`,
`cast_cert_validator.cc`, and the Open Screen cast protocol definitions. This
project's protocol layer (`src/proto.rs`, `src/crypto.rs`, `src/server.rs`) and
[docs/reverse-engineering.md](docs/reverse-engineering.md) were developed by
reading that code and testing against live senders. The implementation is
independent — no Chromium code is copied into this repository — but the message
shapes and the certificate rules it encodes come from that work, so the notice is
reproduced here: [BSD-3-Clause](licenses/BSD-3-Clause.txt), Copyright the Chromium
Authors.

## Android Open Source Project template files (Apache-2.0)

`android/app/src/main/kotlin/io/github/yukarikaname/openchromecast/ui/theme/Color.kt`
and `Theme.kt` derive from the Android Studio project template. They are
Copyright the Android Open Source Project under
[Apache-2.0](licenses/Apache-2.0.txt); the files keep their original license
headers.
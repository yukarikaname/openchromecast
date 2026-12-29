#!/usr/bin/env python3
"""Build a GitHub release body from the version's CHANGELOG.md section.

    python3 scripts/release-notes.py v1.3.0

The changelog is the record of what changed; the release page is that section plus the operational parts
every release carries - the downloads and the known limitations. Exits non-zero when the changelog has no
section for the version, so the workflow can fall back to GitHub's generated notes.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

AFTER = """### Downloads

- **Windows:** x86_64 or ARM64 ZIP, with mpv bundled.
- **macOS:** Apple Silicon app ZIP.
- **Linux:** x86_64 and arm64 DEB/RPM.
- **Android:** `openchromecast-android.apk` (arm64-v8a, armeabi-v7a and x86_64){codes}.

### Known limitations

Senders built on the Google Cast SDK (YouTube, Spotify, Chrome's cast menu) still require a device identity
chaining to Google's Cast root certificates, which only factory-provisioned devices hold; that is a
limitation of this receiver, not of the new sender CLI. Screen mirroring and DRM are out of scope.

See the [build guide](https://github.com/yukarikaname/openchromecast/blob/main/docs/BUILDING.md) and
[troubleshooting guide](https://github.com/yukarikaname/openchromecast/blob/main/docs/TROUBLESHOOTING.md).
"""


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: release-notes.py <tag-or-version>", file=sys.stderr)
        return 2
    version = sys.argv[1].removeprefix("v")
    lines = (ROOT / "CHANGELOG.md").read_text().splitlines()
    pattern = re.compile(r"(?<![0-9.])\[?" + re.escape(version) + r"\]?(?![0-9.])")
    start = next(
        (i for i, line in enumerate(lines) if line.startswith("## ") and pattern.search(line)),
        None,
    )
    if start is None:
        print(f"release-notes.py: CHANGELOG.md has no section for {version}", file=sys.stderr)
        return 1
    end = next(
        (i for i in range(start + 1, len(lines)) if lines[i].startswith("## ")),
        len(lines),
    )
    section = lines[start + 1 : end]
    while section and section[0].strip() == "":
        section.pop(0)
    while section and section[-1].strip() == "":
        section.pop()
    text = "\n".join([f"## OpenChromecast {version}", "", *section])
    match = re.search(r"versionCode (\d+)", text)
    codes = f", versionCode {match.group(1)}" if match else ""
    print(text + "\n\n" + AFTER.format(codes=codes), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())

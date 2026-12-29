#!/usr/bin/env bash
#
# Package the macOS release binary into a zipped, signed `.app` bundle.
#
# The `.app` is marked LSUIElement (menu-bar only, no dock icon) — appropriate
# for a tray/daemon app.
#
# Signing (release only):
#   * SIGN_IDENTITY empty       -> ad-hoc (`codesign -s -`), used for local/dev.
#   * SIGN_IDENTITY set         -> Developer ID signing with hardened runtime,
#     e.g. SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)".
#     This is what the release workflow sets, so signing happens only in CI.
#
# Notarization (optional; requires SIGN_IDENTITY). Provide either an
# App Store Connect API key:
#     NOTARY_KEY_BASE64=...  NOTARY_KEY_ID=...  NOTARY_ISSUER_ID=...
# or an Apple ID + app-specific password:
#     APPLE_ID=...  APPLE_TEAM_ID=...  APPLE_PASSWORD=...
#
# Mac App Store mode (MAS=1):
#   * signs with "Apple Distribution: ..." (override with SIGN_IDENTITY)
#   * embeds the sandbox entitlements (assets/Entitlements.mas.plist)
#   * embeds a provisioning profile from PROVISION_PROFILE=<path> (required
#     for App Store distribution) at Contents/embedded.provisionprofile
#   * skips notarytool (App Store Connect notarizes on upload)
#
# Usage:
#   cargo build --release --target aarch64-apple-darwin
#   bash scripts/package-macos.sh [output.zip]
#
# Example (Developer ID):
#   bash scripts/package-macos.sh dist/OpenChromecast-macos-arm64.zip
# Example (Mac App Store):
#   MAS=1 PROVISION_PROFILE=~/Downloads/OpenChromecast.provisionprofile \
#     bash scripts/package-macos.sh dist/OpenChromecast-mas-arm64.zip

set -euo pipefail

# Temp dirs created during packaging; removed on exit.
TMPDIRS=()
cleanup() { for d in "${TMPDIRS[@]+"${TMPDIRS[@]}"}"; do rm -rf "$d"; done; }
trap cleanup EXIT

APP="OpenChromecast.app"
# Apple Silicon release build; override with BIN=<path> if needed.
BIN="${BIN:-target/aarch64-apple-darwin/release/openchromecast}"
OUT="${1:-dist/OpenChromecast-macos-arm64.zip}"
# The crate's own version, because a default written here goes stale the next time the version is bumped -
# which is how a v1.0.4 release came to ship an app whose Info.plist says 1.0.3. The workflow passes no
# version, so this is the one that is used, and `Cargo.toml` is the only place it is written.
# Read through the script's own path rather than a variable set later: this line runs before most of the
# file has, and `set -u` is unforgiving about that.
VERSION="${2:-$(grep -m1 '^version' "$(dirname "${BASH_SOURCE[0]}")/../Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')}"

# Developer ID codesign identity; empty => ad-hoc signing.
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
# Mac App Store build (sandbox + Apple Distribution signing + embedded profile).
MAS="${MAS:-0}"
if [[ "$MAS" == "1" ]]; then
  SIGN_IDENTITY="${SIGN_IDENTITY:-Apple Distribution: Yuxing Ren (ZK98823LRA)}"
  ENTITLEMENTS="${ENTITLEMENTS:-assets/Entitlements.mas.plist}"
fi
ENTITLEMENTS="${ENTITLEMENTS:-}"
PROVISION_PROFILE="${PROVISION_PROFILE:-}"

# Nothing extra is signed onto a Developer ID build, and that is deliberate rather than an omission. The
# multicast entitlement is a *sandbox* entitlement: it is what lets a sandboxed app do what an unsandboxed
# one may do anyway, and a process claiming it outside the sandbox is killed at spawn - "Launchd job spawn
# failed", which reads like a signing problem and is not one. A Developer ID app reaches the local network
# through the permission the Info.plist asks for below, and needs no entitlement to.
# Notarization credentials (used only when SIGN_IDENTITY is set).
NOTARY_KEY_BASE64="${NOTARY_KEY_BASE64:-}"
NOTARY_KEY_ID="${NOTARY_KEY_ID:-}"
NOTARY_ISSUER_ID="${NOTARY_ISSUER_ID:-}"
APPLE_ID="${APPLE_ID:-}"
APPLE_TEAM_ID="${APPLE_TEAM_ID:-}"
APPLE_PASSWORD="${APPLE_PASSWORD:-}"

if [[ ! -x "$BIN" ]]; then
  echo "error: binary not found: $BIN (run cargo build --release first)" >&2
  exit 1
fi

echo ">> building $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/openchromecast"

# Bundle a self-contained mpv (set MPV_BUNDLE_DIR to a portable mpv layout in
# CI) so macOS users do not have to install mpv. The app resolves it at
# Contents/Resources/mpv/bin/mpv.
if [[ -n "${MPV_BUNDLE_DIR:-}" && -d "$MPV_BUNDLE_DIR" ]]; then
  # MPV_BUNDLE_DIR is a portable mpv layout (bin/mpv + lib/*.dylib). Copy the
  # whole tree so the binary's @executable_path/../lib rpath still resolves.
  mkdir -p "$APP/Contents/Resources/mpv"
  cp -R "$MPV_BUNDLE_DIR/." "$APP/Contents/Resources/mpv/"
  # The Homebrew bottle is declared GPL-2.0-or-later or LGPL-2.1-or-later without pinning the
  # variant, so the bundle carries both texts and a notice recording what was bundled (GPL/LGPL
  # distribution requirements; see THIRD_PARTY.md in the repository).
  cp licenses/GPL-2.0.txt licenses/LGPL-2.1.txt "$APP/Contents/Resources/mpv/"
  mpv_version=$("$MPV_BUNDLE_DIR/bin/mpv" --version 2>/dev/null | head -1 || true)
  cat > "$APP/Contents/Resources/mpv/THIRD-PARTY-NOTICES.txt" <<EOF
mpv (${mpv_version:-unknown}) is bundled with this app, unmodified, as a separate program:
OpenChromecast starts it as a subprocess and talks to it over an IPC socket; no mpv code is
linked into OpenChromecast, whose own license (MIT) is unaffected by mpv's.

mpv is free software; depending on the build variant it is distributed under the GNU General
Public License version 2 (GPL-2.0.txt in this directory) or the GNU Lesser General Public
License version 2.1 (LGPL-2.1.txt). Source: https://github.com/mpv-player/mpv - this build
corresponds to the upstream release named above. Full notices: THIRD_PARTY.md in the repository.
EOF
  echo ">> bundled mpv -> Contents/Resources/mpv/"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>            <string>OpenChromecast</string>
  <key>CFBundleDisplayName</key>     <string>OpenChromecast</string>
  <key>CFBundleIdentifier</key>      <string>io.openchromecast.app</string>
  <key>CFBundleVersion</key>         <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleIconFile</key>        <string>AppIcon</string>
  <key>CFBundleExecutable</key>      <string>openchromecast</string>
  <key>CFBundlePackageType</key>     <string>APPL</string>
  <!-- arm64-only build: App Store validation requires deployment target
       >= 12.0 for single-architecture (non-universal) submissions. -->
  <key>LSMinimumSystemVersion</key>  <string>12.0</string>
  <!-- App Store validation (90242) requires an LSApplicationCategoryType. -->
  <key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
  <key>LSUIElement</key>             <true/>
  <key>NSHighResolutionCapable</key> <true/>
  <key>NSHumanReadableCopyright</key><string>MIT License</string>
  <!-- macOS 15 local-network privacy: without this the .app is silently
       blocked from mDNS, so Cast senders cannot discover it. -->
  <key>NSLocalNetworkUsageDescription</key>
  <string>OpenChromecast advertises itself on your local network so Cast senders (Android VLC, YouTube, ...) can discover and stream to it.</string>
  <key>NSBonjourServices</key>
  <array>
    <string>_googlecast._tcp</string>
  </array>
</dict>
</plist>
PLIST

# Generate the .app icon from the same cast-dot the tray draws, then bundle it
# as AppIcon.icns (must happen before signing so the code signature covers it).
ICON_DIR="$(mktemp -d)"
TMPDIRS+=("$ICON_DIR")
"$BIN" --dump-icon "$ICON_DIR/icon-1024.png"
mkdir -p "$ICON_DIR/AppIcon.iconset"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$ICON_DIR/icon-1024.png" --out "$ICON_DIR/AppIcon.iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z "$d" "$d" "$ICON_DIR/icon-1024.png" --out "$ICON_DIR/AppIcon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICON_DIR/AppIcon.iconset" -o "$APP/Contents/Resources/AppIcon.icns"
echo ">> app icon -> Contents/Resources/AppIcon.icns"

# App Store builds must embed their provisioning profile before signing so
# the code signature covers it.
if [[ "$MAS" == "1" && -n "$PROVISION_PROFILE" ]]; then
  if [[ -f "$PROVISION_PROFILE" ]]; then
    cp "$PROVISION_PROFILE" "$APP/Contents/embedded.provisionprofile"
    echo ">> embedded provisioning profile -> Contents/embedded.provisionprofile"
    # The sandbox needs the FULL entitlement set from the profile
    # (application-identifier, team-identifier, keychain-access-groups, ...),
    # not just our hand-written plist — otherwise the sandbox container can't
    # be created and the app fails to launch ("Launchd job spawn failed").
    # The profile carries only its own keys (app-id/team/multicast) — merge in
    # our app-sandbox + network keys, which the profile does not contain.
    if [[ "$MAS" == "1" ]]; then
      GEN="$(mktemp -d)"
      TMPDIRS+=("$GEN")
      STATIC_ENT="${ENTITLEMENTS:-assets/Entitlements.mas.plist}"
      if security cms -D -i "$PROVISION_PROFILE" 2>/dev/null \
          | plutil -extract Entitlements xml1 -o "$GEN/Entitlements.profile.plist" - 2>/dev/null; then
        if command -v python3 >/dev/null 2>&1; then
          python3 - "$GEN/Entitlements.profile.plist" "$STATIC_ENT" "$GEN/Entitlements.mas.plist" <<'PY'
import plistlib, sys
merged = plistlib.load(open(sys.argv[1], 'rb'))
merged.update(plistlib.load(open(sys.argv[2], 'rb')))
merged.update(plistlib.load(open('assets/Entitlements.nested.plist', 'rb')))
with open(sys.argv[3], 'wb') as f:
    plistlib.dump(merged, f)
PY
          ENTITLEMENTS="$GEN/Entitlements.mas.plist"
          echo ">> entitlements merged from provisioning profile + sandbox/network"
        else
          ENTITLEMENTS="$GEN/Entitlements.profile.plist"
          echo ">> entitlements from provisioning profile only (python3 not found)"
        fi
      else
        echo "warning: could not extract Entitlements from profile; falling back to $ENTITLEMENTS" >&2
      fi
    fi
  else
    echo "warning: PROVISION_PROFILE not found: $PROVISION_PROFILE" >&2
  fi
fi

# Downloaded profiles/assets carry com.apple.quarantine (set by the browser),
# which App Store validation rejects (ITMS-91109). Strip ALL extended
# attributes BEFORE signing so the code signature covers the clean state.
xattr -cr "$APP" 2>/dev/null || true

# App Store sandbox (90296) requires EVERY executable in the bundle to carry
# the app-sandbox entitlement — including the bundled mpv. It must ALSO carry
# application-identifier (libsecinit_appsandbox SIGTRAPs at spawn without it)
# plus its own embedded provisioning profile (else TestFlight flags 90885).
if [[ -n "$SIGN_IDENTITY" && -d "$APP/Contents/Resources/mpv" ]]; then
  # Nested code is not the app and has no entitlements of its own - except under the App Sandbox, where
  # every executable in the bundle must carry app-sandbox. `${arr[@]+...}` is the empty-array-safe form:
  # macOS still ships bash 3.2 for scripts, where a bare `"${arr[@]}"` under `set -u` is an error.
  NESTED_ARGS=(--entitlements assets/Entitlements.nested.plist)
  if [[ "$MAS" == "1" && -n "$ENTITLEMENTS" ]]; then
    NESTED_ARGS=(--entitlements "$ENTITLEMENTS")
    [[ -n "$PROVISION_PROFILE" ]] && NESTED_ARGS+=(--provisioning-profile "$PROVISION_PROFILE")
  fi
  for exe in "$APP/Contents/Resources/mpv/bin/"*; do
    if [[ -f "$exe" && -x "$exe" ]]; then
      echo ">> signing bundled executable: ${exe#"$APP"/}"
      codesign --force --options runtime ${NESTED_ARGS[@]+"${NESTED_ARGS[@]}"} --sign "$SIGN_IDENTITY" "$exe"
    fi
  done
  # App Store validation also requires every dylib in the bundle to carry a
  # real signature (ad-hoc/unsigned dylibs are rejected). Dylibs are libraries,
  # so they get a plain signature — no sandbox entitlement needed.
  while IFS= read -r dylib; do
    echo ">> signing bundled dylib: ${dylib#"$APP"/}"
    codesign --force --options runtime --sign "$SIGN_IDENTITY" "$dylib"
  done < <(find "$APP/Contents/Resources/mpv" -name '*.dylib' -type f)
fi

if [[ -n "$SIGN_IDENTITY" ]]; then
  if [[ -n "$ENTITLEMENTS" && -f "$ENTITLEMENTS" ]]; then
    echo ">> signing (hardened runtime + entitlements)"
    codesign --force --options runtime --entitlements "$ENTITLEMENTS" --sign "$SIGN_IDENTITY" "$APP"
  else
    echo ">> signing (hardened runtime)"
    codesign --force --options runtime --sign "$SIGN_IDENTITY" "$APP"
  fi
else
  echo ">> ad-hoc codesign (no SIGN_IDENTITY)"
  codesign --force --sign - "$APP"
fi

if [[ "$MAS" == "1" ]]; then
  echo ">> MAS build: verifying sandbox entitlements"
  codesign -d --entitlements :- "$APP" 2>/dev/null | grep -E 'app-sandbox|network|multicast' | sed 's/^/    /' || true
  echo ">> MAS build: NOT notarized here — App Store Connect notarizes on upload."
  echo ">> Upload with: xcrun altool --upload-app -f '$OUT' -t macos \\
  --apiKey <KEY_ID> --apiIssuer <ISSUER_ID>"
fi

echo ">> zipping -> $OUT"
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
ditto -c -k --keepParent "$APP" "$OUT"

if [[ "$MAS" != "1" && -n "$SIGN_IDENTITY" && ( -n "$NOTARY_KEY_BASE64" || -n "$APPLE_ID" ) ]]; then
  echo ">> notarizing..."
  STAGE="$(mktemp -d)"
  TMPDIRS+=("$STAGE")
  ditto -x -k "$OUT" "$STAGE"
  if [[ -n "$NOTARY_KEY_BASE64" ]]; then
    echo "$NOTARY_KEY_BASE64" | base64 --decode > "$STAGE/AuthKey_$NOTARY_KEY_ID.p8"
    # Self-check the notary credentials so a 401 can be traced to one field.
    # (HTTP 401 from notarytool = the API-key auth was rejected.)
    ok=1
    if [[ -z "$NOTARY_KEY_ID" ]]; then
      echo "!! NOTARY_KEY_ID is empty" >&2; ok=0
    else
      echo "   NOTARY_KEY_ID: ${#NOTARY_KEY_ID} chars, matches .p8 name: $([[ -f "$STAGE/AuthKey_$NOTARY_KEY_ID.p8" ]] && echo yes || echo no)"
    fi
    if [[ -z "$NOTARY_ISSUER_ID" ]]; then
      echo "!! NOTARY_ISSUER_ID is empty" >&2; ok=0
    elif [[ ! "$NOTARY_ISSUER_ID" =~ ^[0-9A-Fa-f-]{36}$ ]]; then
      echo "!! NOTARY_ISSUER_ID does not look like a 36-char UUID: ${#NOTARY_ISSUER_ID} chars" >&2; ok=0
    else
      echo "   NOTARY_ISSUER_ID: 36-char UUID ok (ends ...${NOTARY_ISSUER_ID: -4})"
    fi
    if grep -q -- '-----BEGIN PRIVATE KEY-----' "$STAGE/AuthKey_$NOTARY_KEY_ID.p8"; then
      echo "   AuthKey .p8: valid PEM private key"
    else
      echo "!! AuthKey .p8 is NOT a valid PEM private key (base64 content wrong?)" >&2; ok=0
    fi
    [[ "$ok" -eq 0 ]] && { echo ">> aborting: fix the flagged notary credential(s) above" >&2; exit 1; }
    SUBMIT_OUT="$(mktemp)"
    xcrun notarytool submit "$OUT" \
      --key "$STAGE/AuthKey_$NOTARY_KEY_ID.p8" \
      --key-id "$NOTARY_KEY_ID" \
      --issuer "$NOTARY_ISSUER_ID" \
      --wait 2>&1 | tee "$SUBMIT_OUT"
    # A rejected submission is the one failure with no local signal: the app is signed, and it is stapling
    # that fails afterwards. Fetch its log and print the issues rather than leaving a bare "Invalid".
    if grep -q "status: Invalid" "$SUBMIT_OUT"; then
      SUB_ID="$(sed -n 's/^ *id: //p' "$SUBMIT_OUT" | tail -1)"
      echo ">> notarization was rejected; reading the log for $SUB_ID"
      xcrun notarytool log "$SUB_ID" "$STAGE/notary.json" \
        --key "$STAGE/AuthKey_$NOTARY_KEY_ID.p8" \
        --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER_ID" >/dev/null 2>&1 || true
      python3 -c "import json,sys; d=json.load(open(sys.argv[1])); [print('  ', i.get('severity'), i.get('path'), '-', i.get('message')) for i in d.get('issues', [])]" "$STAGE/notary.json" 2>/dev/null || echo "  (no log fetched)"
    fi
  else
    xcrun notarytool submit "$OUT" \
      --apple-id "$APPLE_ID" \
      --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_PASSWORD" \
      --wait
  fi
  echo ">> stapling notarization ticket"
  xcrun stapler staple "$STAGE/$APP"
  ditto -c -k --keepParent "$STAGE/$APP" "$OUT"
else
  echo ">> not notarizing (set SIGN_IDENTITY plus notary credentials to enable)"
fi

echo ">> done: $OUT"

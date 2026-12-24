#!/usr/bin/env bash
# Package the Linux desktop binary as .deb and .rpm, for a CI artifact or a release.
#
#   scripts/package-linux.sh <binary> <artifact> <goarch> [version]
#
# `binary` is the built openchromecast (release, for the target the runner built); `artifact` is the dist
# name without the suffix (`openchromecast-linux-x86_64`); `goarch` is nFPM's GOARCH name (amd64 / arm64);
# the version defaults to Cargo.toml and a leading `v` (a tag) is stripped. Needs nFPM on PATH:
#   go install github.com/goreleaser/nfpm/v2/cmd/nfpm@v2.49.2
set -euo pipefail

bin=${1:?usage: package-linux.sh <binary> <artifact> <goarch> [version]}
artifact=${2:?usage: package-linux.sh <binary> <artifact> <goarch> [version]}
goarch=${3:?usage: package-linux.sh <binary> <artifact> <goarch> [version]}
version=${4:-}

root=$(cd "$(dirname "$0")/.." && pwd)
bin=$(cd "$(dirname "$bin")" && pwd)/$(basename "$bin")

if ! command -v nfpm >/dev/null 2>&1; then
  echo "package-linux.sh: nfpm is not on PATH (go install github.com/goreleaser/nfpm/v2/cmd/nfpm@v2.49.2)" >&2
  exit 1
fi
if [ -z "$version" ]; then
  version=$(grep -m1 '^version' "$root/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')
fi
version=${version#v}

cd "$root"
mkdir -p dist/stage
cp "$bin" dist/stage/openchromecast
chmod 0755 dist/stage/openchromecast

GOARCH="$goarch" VERSION="$version" nfpm package \
  --config packaging/nfpm.yaml --packager deb \
  --target "dist/$artifact.deb"
GOARCH="$goarch" VERSION="$version" nfpm package \
  --config packaging/nfpm.yaml --packager rpm \
  --target "dist/$artifact.rpm"

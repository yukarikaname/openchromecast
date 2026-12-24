#!/usr/bin/env bash
# Local CI: the checks ci.yml runs, runnable on a workstation.
#
#   scripts/ci.sh [fmt|clippy|test|android|all]...
#
# No subcommand means all. `android` builds and checks the Android app the way android.yml does and is
# skipped when there is no Android SDK (set ANDROID_HOME to say where one is). Packaging is not run: it
# fetches mpv and nFPM from the network, which CI does for its artifacts.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

step() { printf '\n\033[1m== %s\033[0m\n' "$*"; }

run_fmt() {
  step fmt
  cargo fmt --all -- --check
}

run_clippy() {
  step clippy
  cargo clippy --all-targets --locked -- -D warnings
}

run_test() {
  step test
  cargo test --release --locked
}

run_android() {
  local sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
  if [ ! -d "$sdk" ]; then
    step "android - skipped, no SDK at $sdk (set ANDROID_HOME)"
    return
  fi
  step android
  ANDROID_HOME="$sdk" ANDROID_SDK_ROOT="$sdk" bash android/check.sh all
}

commands=("$@")
if [ ${#commands[@]} -eq 0 ]; then
  commands=(all)
fi
for command in "${commands[@]}"; do
  case "$command" in
    fmt) run_fmt ;;
    clippy) run_clippy ;;
    test) run_test ;;
    android) run_android ;;
    all)
      run_fmt
      run_clippy
      run_test
      run_android
      ;;
    *)
      echo "scripts/ci.sh: unknown step '$command' (fmt|clippy|test|android|all)" >&2
      exit 2
      ;;
  esac
done

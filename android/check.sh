#!/usr/bin/env bash
# Build the Android app the way the workflows do, so a workstation and a runner run the same steps.
#
#   android/check.sh [debug|release|all] [extra gradle args...]
#
# `debug` (the default) assembles the debug APK, runs the unit tests and lint; `release` assembles the
# release APK and bundle; `all` runs both. ANDROID_HOME (or ANDROID_SDK_ROOT) picks the SDK, defaulting to
# the Mac's usual location; the NDK is whichever sits under $ANDROID_HOME/ndk, newest first, as
# build-rust.sh expects. Extra arguments go to Gradle as-is - e.g. a local JDK 17 toolchain path:
#   android/check.sh debug -Porg.gradle.java.installations.paths=/opt/homebrew/opt/openjdk@17/libexec/openjdk.jdk/Contents/Home
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
mode=${1:-debug}
if [ $# -gt 0 ]; then
  shift
fi
case "$mode" in
  debug) tasks=(:app:assembleDebug :app:testDebugUnitTest :app:lintDebug) ;;
  release) tasks=(:app:assembleRelease :app:bundleRelease) ;;
  all) tasks=(:app:assembleDebug :app:testDebugUnitTest :app:lintDebug :app:assembleRelease :app:bundleRelease) ;;
  *)
    echo "usage: android/check.sh [debug|release|all] [extra gradle args...]" >&2
    exit 2
    ;;
esac

sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}
if [ ! -d "$sdk" ]; then
  echo "android/check.sh: no Android SDK at $sdk (set ANDROID_HOME)" >&2
  exit 1
fi
export ANDROID_HOME="$sdk"
export ANDROID_SDK_ROOT="$sdk"

bash "$root/android/build-rust.sh"
cd "$root/android"
./gradlew --no-daemon "${tasks[@]}" "$@"

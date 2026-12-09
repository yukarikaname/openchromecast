#!/bin/sh
# Build the debug APK, the signed release APK and the bundle Google Play takes, then check the signature.
#
#   android/release.sh
#
# The upload key is `keystore/upload.jks`, beside `keystore.properties`; neither is in the tree. Play Signs the
# shipped app with its own key, so this is the upload key: back it up, and never regenerate it for a build that
# goes to the same listing.
set -e

root=$(cd "$(dirname "$0")" && pwd)
cd "$root"

export JAVA_HOME=${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
build_tools=$(ls -d "$sdk"/build-tools/* 2>/dev/null | tail -1)
if [ -z "$build_tools" ]; then
	echo "release: no build-tools under $sdk" >&2
	exit 1
fi

./gradlew :app:assembleDebug :app:assembleRelease :app:bundleRelease

debug=app/build/outputs/apk/debug/app-debug.apk
release=app/build/outputs/apk/release/app-release.apk
bundle=app/build/outputs/bundle/release/app-release.aab

echo
echo "== debug apk"
ls -l "$debug" | awk '{print $5, $9}'
echo "== release apk"
"$build_tools/apksigner" verify --print-certs "$release" | head -6
echo "== bundle (Play)"
ls -l "$bundle" | awk '{print $5, $9}'
echo
shasum -a 256 "$debug" "$release" "$bundle"

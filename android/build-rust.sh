#!/bin/sh
# Build the receiver as the shared object the app loads, for every ABI, into the folder Gradle packages.
#
#   android/build-rust.sh
#
# The protocol layer is the same crate the desktop binary runs - a cast is not reimplemented per platform -
# and this is the only step that is Android's: the NDK's clang as the linker, and the output named after the
# ABI directory Gradle expects.
set -e

root=$(cd "$(dirname "$0")/.." && pwd)
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
ndk=${ANDROID_NDK_HOME:-$(ls -d "$sdk"/ndk/* 2>/dev/null | tail -1)}
if [ -z "$ndk" ] || [ ! -d "$ndk" ]; then
	echo "build-rust: no NDK under $sdk/ndk" >&2
	exit 1
fi
# The NDK ships one prebuilt toolchain per host; name the one this machine has instead of assuming a Mac.
toolchain=$ndk/toolchains/llvm/prebuilt/$(ls "$ndk/toolchains/llvm/prebuilt" | head -1)

# rust-target:gradle-abi:ndk-clang-wrapper. The wrapper is spelled out because armv7 breaks the
# pattern twice: its NDK clang is armv7a-*, not armv7-*, and cargo silently drops
# CARGO_TARGET_<TRIPLE>_LINKER for this triple and links with the host cc instead. --config is
# honoured for every target, so all three take the linker that way; the build scripts still read
# their compiler from the CC_* variables.
for entry in \
	aarch64-linux-android:arm64-v8a:aarch64-linux-android26-clang \
	armv7-linux-androideabi:armeabi-v7a:armv7a-linux-androideabi26-clang \
	x86_64-linux-android:x86_64:x86_64-linux-android26-clang
do
	target=${entry%%:*}
	rest=${entry#*:}
	abi=${rest%%:*}
	wrapper=${rest#*:}
	clang=$toolchain/bin/$wrapper
	export "CC_$(echo "$target" | tr '-' '_')=$clang"
	export "CXX_$(echo "$target" | tr '-' '_')=$clang"
	export "AR_$(echo "$target" | tr '-' '_')=$toolchain/bin/llvm-ar"
	cargo build --manifest-path "$root/Cargo.toml" --lib --release --target "$target" \
		--config "target.$target.linker=\"$clang\""
	mkdir -p "$root/android/app/src/main/jniLibs/$abi"
	cp "$root/target/$target/release/libopenchromecast.so" "$root/android/app/src/main/jniLibs/$abi/"
done

echo "build-rust: jniLibs written"

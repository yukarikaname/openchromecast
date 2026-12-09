#!/bin/sh
# Build the receiver as the shared object the app loads, for both ABIs, into the folder Gradle packages.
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

for pair in aarch64-linux-android:arm64-v8a x86_64-linux-android:x86_64; do
	target=${pair%%:*}
	abi=${pair##*:}
	export "CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER=$toolchain/bin/$target"26-clang
	export "CC_$(echo "$target" | tr '-' '_')=$toolchain/bin/$target"26-clang
	export "AR_$(echo "$target" | tr '-' '_')=$toolchain/bin/llvm-ar"
	cargo build --manifest-path "$root/Cargo.toml" --lib --release --target "$target"
	mkdir -p "$root/android/app/src/main/jniLibs/$abi"
	cp "$root/target/$target/release/libopenchromecast.so" "$root/android/app/src/main/jniLibs/$abi/"
done

echo "build-rust: jniLibs written"

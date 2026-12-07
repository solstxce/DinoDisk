#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/27.1.12297006}"

TOOLCHAIN="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android24-clang"
export CC_aarch64_linux_android="$TOOLCHAIN/aarch64-linux-android24-clang"
export AR_aarch64_linux_android="$TOOLCHAIN/llvm-ar"

cd "$SCRIPT_DIR"
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,--gc-sections -C link-arg=-Wl,--icf=all -C link-arg=-Wl,-z,max-page-size=16384"
rustup run 1.97.1 cargo build --target aarch64-linux-android --lib --profile release-android

mkdir -p android/app/src/main/jniLibs/arm64-v8a
rm -f android/app/src/main/jniLibs/arm64-v8a/libc++_shared.so
cp target/aarch64-linux-android/release-android/libdinodisk_slint.so android/app/src/main/jniLibs/arm64-v8a/

cd android
./gradlew assembleRelease

echo "Built APK: $SCRIPT_DIR/android/app/build/outputs/apk/release/app-release.apk"

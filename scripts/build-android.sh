#!/usr/bin/env bash
#
# Build `libweb2md.so` for every Android ABI and write it straight into
# `android/web2md/src/main/jniLibs/<abi>/`, where Gradle packages it into the
# AAR / APK.
#
# Prerequisites:
#   * Rust with the Android targets:
#       rustup target add aarch64-linux-android armv7-linux-androideabi \
#           i686-linux-android x86_64-linux-android
#   * cargo-ndk (v4):  cargo install cargo-ndk
#   * An Android NDK (r23 or newer), either:
#       - set ANDROID_NDK_HOME, or
#       - pass it as the first argument: scripts/build-android.sh /path/to/ndk
#
# Usage:
#   scripts/build-android.sh [path-to-android-ndk]
#
# Afterwards, `cd android && ./gradlew :app:assembleDebug` produces an APK with
# all four ABIs.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Matches `minSdk` in android/web2md/build.gradle.kts.
PLATFORM="${WEB2MD_ANDROID_PLATFORM:-24}"
JNI_LIBS="android/web2md/src/main/jniLibs"

if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "error: cargo-ndk is not installed. Run: cargo install cargo-ndk" >&2
  exit 1
fi

NDK="${1:-${ANDROID_NDK_HOME:-${ANDROID_NDK:-}}}"
if [[ -z "$NDK" ]]; then
  echo "error: set ANDROID_NDK_HOME or pass the NDK path as $0 <path>" >&2
  exit 1
fi
if [[ ! -d "$NDK" ]]; then
  echo "error: NDK directory not found: $NDK" >&2
  exit 1
fi
if [[ ! -x "$NDK/ndk-build" ]]; then
  echo "error: $NDK does not look like an Android NDK (no ndk-build script)" >&2
  exit 1
fi

export ANDROID_NDK_HOME="$NDK"

echo "==> Installing Rust Android targets"
rustup target add aarch64-linux-android armv7-linux-androideabi \
  i686-linux-android x86_64-linux-android

echo "==> Building libweb2md.so for all ABIs (profile: mobile-release, API $PLATFORM)"
# `--no-default-features --features jni` keeps the daemon (actix-web) out of the
# Android binary: only the Boa JavaScript engine, the C ABI and the JNI bindings
# are compiled in. `-o` writes each library to jniLibs/<abi>/.
cargo ndk \
  -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 \
  -P "$PLATFORM" \
  -o "$JNI_LIBS" \
  build --lib --profile mobile-release \
  --no-default-features --features jni

echo "==> Checking the produced libraries"
for abi in arm64-v8a armeabi-v7a x86_64 x86; do
  lib="$JNI_LIBS/$abi/libweb2md.so"
  if [[ ! -f "$lib" ]]; then
    echo "error: expected $lib to exist" >&2
    exit 1
  fi
  echo "    $lib ($(du -h "$lib" | cut -f1))"
done

echo
echo "Done. Build the Android app with:"
echo "  cd android && ./gradlew :app:assembleDebug"

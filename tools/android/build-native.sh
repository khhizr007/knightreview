#!/usr/bin/env bash
# Builds the phone app's native library (libreview_mobile.so: the review server's code and
# Stockfish 18, backend/crates/review-mobile) for every Android ABI, into the app's jniLibs.
# Run it in Linux or WSL before Gradle (docs/mobile.md, "Building the APK").
#
#   tools/android/build-native.sh             # all four ABIs
#   tools/android/build-native.sh arm64-v8a   # one ABI (a quicker build for a test phone)
#
# Needs: Rust with the Android targets (rustup target add aarch64-linux-android
# armv7-linux-androideabi x86_64-linux-android i686-linux-android), cargo-ndk
# (cargo install cargo-ndk), and the NDK r28 or newer (ANDROID_NDK_HOME, or the newest one under
# ANDROID_HOME/ndk). The Stockfish source and networks are fetched on first use.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
out="$repo/frontend/android/app/src/main/jniLibs"

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/tools/android-sdk}}"
  ANDROID_NDK_HOME="$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -1)"
  export ANDROID_NDK_HOME
fi
if [ ! -d "${ANDROID_NDK_HOME:-}" ]; then
  echo "error: no Android NDK found; set ANDROID_NDK_HOME" >&2
  exit 1
fi
echo "NDK: $ANDROID_NDK_HOME"

bash "$repo/tools/stockfish/fetch.sh"

abis=("$@")
if [ ${#abis[@]} -eq 0 ]; then
  abis=(arm64-v8a armeabi-v7a x86_64 x86)
fi
targets=()
for abi in "${abis[@]}"; do targets+=(-t "$abi"); done

# A clean set: an ABI left over from an earlier build would ship a stale library.
rm -rf "$out"
mkdir -p "$out"
cd "$repo/backend"
# minSdk 24 (frontend/android/variables.gradle).
cargo ndk "${targets[@]}" --platform 24 -o "$out" build --profile mobile -p review-mobile
ls -l "$out"/*/

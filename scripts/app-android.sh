#!/bin/sh
# Builds the app, installs it on the connected Android device, and starts it.
#
# Usage: scripts/app-android.sh
# The script needs ANDROID_HOME, the folder of the Android SDK, with the NDK
# of `crates/vale-app/android/app/build.gradle.kts` in it. It needs
# `cargo-ndk` and the Rust target `aarch64-linux-android`.
# Set ANDROID_SERIAL to choose one of several connected devices.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
project="$root/crates/vale-app/android"

: "${ANDROID_HOME:?Set ANDROID_HOME to the folder of the Android SDK.}"
ndk_version="$(sed -n 's/.*ndkVersion = "\(.*\)".*/\1/p' "$project/app/build.gradle.kts")"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/$ndk_version}"
adb="$ANDROID_HOME/platform-tools/adb"

command -v cargo-ndk > /dev/null || { echo "Install cargo-ndk: cargo install cargo-ndk" >&2; exit 1; }
rustup target list --installed | grep -qx aarch64-linux-android ||
    { echo "Install the Rust target: rustup target add aarch64-linux-android" >&2; exit 1; }
[ -d "$ANDROID_NDK_HOME" ] ||
    { echo "Install the NDK: sdkmanager \"ndk;$ndk_version\"" >&2; exit 1; }

echo "1. Find the device"
"$adb" get-state > /dev/null 2>&1 ||
    { echo "No Android device is connected. Turn on USB debugging, and connect the device." >&2; exit 1; }

echo "2. Build the app"
(cd "$project" && ./gradlew --quiet assembleRelease)

echo "3. Install the app"
"$adb" install -r "$project/app/build/outputs/apk/release/app-release.apk"

echo "4. Start the app"
"$adb" shell am start -n dev.vale.app/.MainActivity

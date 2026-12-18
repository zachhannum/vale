#!/bin/sh
# Builds the Rust library of Vale for Android, and puts it in the folder of
# the native libraries of the Gradle project. Gradle runs this script.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to the folder of the Android NDK.}"
export CMAKE_TOOLCHAIN_FILE="$here/toolchain.cmake"
cd "$root"
exec cargo ndk -t arm64-v8a -P 29 -o "$here/app/src/main/jniLibs" build --release -p vale-android

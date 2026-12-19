#!/bin/sh
# Builds the Rust library of Vale for Android, and puts it in the folder of
# the native libraries of the Gradle project. Gradle runs this script.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to the folder of the Android NDK.}"
# VALE_ANDROID_ABI chooses the ABI. The default is arm64-v8a.
abi="${VALE_ANDROID_ABI:-arm64-v8a}"
export VALE_ANDROID_ABI="$abi"
export CMAKE_TOOLCHAIN_FILE="$here/toolchain.cmake"
cd "$root"
# The library needs libc++_shared.so of the NDK. The flag puts it beside the library.
exec cargo ndk -t "$abi" -P 29 --link-libcxx-shared -o "$here/app/src/main/jniLibs" build --release -p vale-android

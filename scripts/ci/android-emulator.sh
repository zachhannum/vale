#!/bin/sh
# Installs the APK on the running emulator, starts the app, and keeps the
# logcat and a screenshot in the output folder. The script fails if the app
# is not running after the wait.
#
# Usage: scripts/ci/android-emulator.sh <apk> <output folder> [seconds]
set -u
apk="$1"
out="$2"
wait="${3:-30}"
package=dev.vale.app
mkdir -p "$out"

adb wait-for-device
adb shell getprop ro.product.cpu.abilist > "$out/device.txt"
adb shell getprop ro.build.version.release >> "$out/device.txt"
adb shell dumpsys SurfaceFlinger | grep -i -m 5 -E 'vulkan|GLES' >> "$out/device.txt"

adb install -r "$apk" || exit 1
adb logcat -c
adb shell am start -W -n "$package/.MainActivity"
sleep "$wait"

adb exec-out screencap -p > "$out/screen.png"
adb logcat -d -v threadtime > "$out/logcat.txt"
adb logcat -d -b crash > "$out/crash.txt"
adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity' > "$out/activity.txt"

pid="$(adb shell pidof "$package" | tr -d '\r')"
grep -E 'FATAL|panicked|AndroidRuntime|DEBUG   :|vale' "$out/logcat.txt" | head -n 200
if [ -z "$pid" ]; then
    echo "::error::The app is not running ${wait} s after it started."
    cat "$out/crash.txt"
    exit 1
fi
echo "The app runs with the process ID $pid."

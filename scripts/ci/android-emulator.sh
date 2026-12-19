#!/bin/sh
# Installs the APK on the running emulator, starts the app, makes a new
# world, and keeps the logcat and a screenshot of each step in the output
# folder. The script fails if the app stops, or if the middle of the screen
# does not show the globe.
#
# The taps are for the emulator of a Pixel Tablet in landscape, 2560 x 1600
# pixels at a scale of 2.
#
# Usage: scripts/ci/android-emulator.sh <apk> <output folder>
set -u
apk="$1"
out="$2"
package=dev.vale.app
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out"

# Keeps the logs, and fails if the app is not running.
check() {
    adb logcat -d -v threadtime > "$out/logcat.txt"
    adb logcat -d -b crash > "$out/crash.txt"
    if [ -z "$(adb shell pidof "$package" | tr -d '\r')" ]; then
        grep -E 'FATAL|panicked|AndroidRuntime|DEBUG   :|RustStdoutStderr' "$out/logcat.txt" | head -n 200
        echo "::error::The app stopped at the step: $1."
        cat "$out/crash.txt"
        exit 1
    fi
}

shot() {
    adb exec-out screencap -p > "$out/$1.png"
}

adb wait-for-device
adb shell getprop ro.product.cpu.abilist > "$out/device.txt"
adb shell getprop ro.build.version.release >> "$out/device.txt"
adb shell wm size >> "$out/device.txt"
adb shell wm density >> "$out/device.txt"

adb install -r "$apk" || exit 1
adb logcat -c
adb shell am start -W -n "$package/.MainActivity"
sleep 20
shot 1-start
check "start"

echo "Tap New world"
adb shell input tap 2404 120
sleep 5
shot 2-new-world
check "New world"

echo "Tap Create world"
adb shell input tap 1280 936
sleep 40
shot 3-globe
check "Create world"

adb exec-out screencap > "$out/globe.raw"
python3 "$here/android-globe.py" "$out/globe.raw" || exit 1
rm "$out/globe.raw"
echo "The app made a world and shows the globe."

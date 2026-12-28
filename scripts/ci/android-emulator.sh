#!/bin/sh
# Installs the APK on the running emulator, starts the app, makes a new
# world, and keeps the logcat and a screenshot of each step in the output
# folder. It then imports a GeoJSON file, copies a text, exports a PDF, and
# reports low memory. At the end, it uses the files provider, shares the log,
# opens the file browser, and runs the instrumentation tests. The script fails
# if the app stops, if the emulator stops, if the screen does not show the
# globe, or if one of the other steps fails.
#
# The taps are for the emulator of a Pixel Tablet in landscape, 2560 x 1600
# pixels at a scale of 2.
#
# Usage: scripts/ci/android-emulator.sh <apk> <test apk> <output folder>
set -u
apk="$1"
test_apk="$2"
out="$3"
package=dev.vale.app
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out"

# Each command has a time limit, because `adb` can wait without end for an
# emulator that stopped.
limit=60
adb() {
    timeout -k 5 "$limit" adb "$@"
}

# Fails if the emulator does not answer. A driver crash of the emulator takes
# the whole emulator with it, and leaves no crash in the logcat.
# Usage: answers <step>
answers() {
    for try in 1 2 3; do
        [ "$(limit=20 && adb shell echo here | tr -d '\r')" = here ] && return 0
        sleep 5
    done
    echo "::error::The emulator stopped or does not answer at the step: $1. A shader can crash its Vulkan driver, SwiftShader."
    tail -n 20 "$out/emulator.log" 2> /dev/null
    exit 1
}

# Keeps the logs, and fails if the app is not running.
check() {
    answers "$1"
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
answers "device"
adb shell getprop ro.product.cpu.abilist > "$out/device.txt"
adb shell getprop ro.build.version.release >> "$out/device.txt"
adb shell wm size >> "$out/device.txt"
adb shell wm density >> "$out/device.txt"

(limit=300 && adb install -r "$apk") || exit 1
adb logcat -c
adb shell am start -W -n "$package/.MainActivity"

# Waits up to 120 seconds for the first frame of the app.
drawn=no
for i in $(seq 24); do
    sleep 5
    check "start"
    adb exec-out screencap > "$out/screen.raw"
    if python3 "$here/android-globe.py" "$out/screen.raw" drawn; then
        drawn=yes
        break
    fi
done
rm -f "$out/screen.raw"
shot 1-start
if [ "$drawn" = no ]; then
    echo "::error::The app did not draw a frame."
    exit 1
fi

# Taps x, y until the pixel px, py does not have the color of the background,
# and then keeps a screenshot. Android can lose a tap while it finishes its
# boot, so the function taps again if the screen does not change. Each tap
# has 60 seconds.
# Usage: tap_until <step> <screenshot> <x> <y> <px> <py>
tap_until() {
    for try in 1 2 3; do
        echo "Tap $1"
        adb shell input tap "$3" "$4"
        for i in $(seq 12); do
            sleep 5
            check "$1"
            adb exec-out screencap > "$out/screen.raw"
            if python3 "$here/android-globe.py" "$out/screen.raw" "$5" "$6"; then
                rm "$out/screen.raw"
                shot "$2"
                return 0
            fi
        done
    done
    shot "$2"
    return 1
}

# The button "Create world" of the dialog is at 1280, 936.
tap_until "New world" 2-new-world 2404 120 1280 936 || {
    echo "::error::The dialog New world did not open."
    exit 1
}

# The point 1280, 1200 is on the globe and below the dialog.
tap_until "Create world" 3-globe 1280 936 1280 1200 || {
    echo "::error::The middle of the screen does not show the globe."
    exit 1
}
echo "The app made a world and shows the globe."

fail() {
    shot failed
    check "$1"
    adb shell cat "$log" > "$out/vale-log.txt"
    echo "::error::$1"
    exit 1
}

# Keeps the views of the screen in views.xml until one of them has the value
# in the attribute, and then taps it. Vale has no views of its own.
# Usage: tap_view <attribute> <value> <tries>
tap_view() {
    for i in $(seq "$3"); do
        adb shell uiautomator dump /sdcard/views.xml > /dev/null 2>&1
        adb exec-out cat /sdcard/views.xml > "$out/views.xml"
        if at="$(python3 "$here/android-node.py" "$out/views.xml" "$1" "$2")"; then
            echo "Tap $2 at $at"
            # shellcheck disable=SC2086
            adb shell input tap $at
            return 0
        fi
        sleep 3
    done
    return 1
}

# Waits up to 60 seconds for a line of the log of Vale.
logged() {
    for i in $(seq 20); do
        adb shell cat "$log" | grep -q "$1" && return 0
        sleep 3
    done
    return 1
}

# The log is in the private folder of the app, so the script reads it as root.
adb root
adb wait-for-device
log="/data/data/$package/files/Projects/vale-log.txt"

# The plus button of the Layers panel, and "GeoJSON…".
name="vale-ci.geojson"
echo '{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"Box"},"geometry":{"type":"Polygon","coordinates":[[[-30,-30],[30,-30],[30,30],[-30,30],[-30,-30]]]}}]}' > "$out/$name"
adb push "$out/$name" "/sdcard/Download/$name"
adb shell input tap 2488 236
sleep 5
shot 4-add
adb shell input tap 1624 932
# The picker opens on "Recent", which can stay empty. "Downloads" is in the
# drawer.
tap_view text "$name" 5 || {
    tap_view content-desc "Show roots" 5
    tap_view text "Downloads" 10
    tap_view text "$name" 10
} || fail "The document picker does not show the GeoJSON file."
logged "pick file: copied" || fail "The app did not copy the picked file."
sleep 10
shot 5-import
check "GeoJSON"

# The menu of the worlds, "About Vale", "Copy version", and the close button.
adb shell input tap 72 108
sleep 5
adb shell input tap 332 978
sleep 5
adb shell input tap 1280 856
sleep 3
shot 6-copy
adb shell input tap 1588 236
sleep 5

# The menu of the worlds, "Export…", and the button of the form.
adb shell input tap 72 108
sleep 5
adb shell input tap 332 858
sleep 5
shot 7-export
adb shell input tap 1692 236

# The name of the file is the text from the clipboard: Control and A, and
# then Paste.
tap_view class "EditText" 15 || fail "Android did not ask for the place of the export."
adb shell input keycombination 113 29
adb shell input keyevent KEYCODE_PASTE
sleep 3
shot 8-save
tap_view resource-id "button1" 5 || tap_view text "Save" 5 || fail "The save dialog has no button."
logged "save export: saved" || fail "The app did not save the export."
adb shell ls /sdcard/Download | tee "$out/downloads.txt"
grep -q '^Vale 0' "$out/downloads.txt" || fail "The clipboard did not have the text of Vale."
pdf="$(grep '^Vale 0' "$out/downloads.txt" | head -n 1)"
adb exec-out "cat '/sdcard/Download/$pdf'" > "$out/export.pdf"
[ "$(head -c 5 "$out/export.pdf")" = "%PDF-" ] || fail "The saved file is not a PDF."
sleep 5
shot 9-saved
check "Export"

# The form again, and its share icon.
adb shell input tap 72 108
sleep 5
adb shell input tap 332 858
sleep 5
adb shell input tap 1552 236
shared=no
for i in $(seq 20); do
    if adb shell dumpsys activity activities | grep -q 'ResumedActivity.*Chooser'; then
        shared=yes
        break
    fi
    sleep 3
done
[ "$shared" = yes ] || fail "The share sheet did not open."
sleep 5
shot 10-share
adb shell input keyevent KEYCODE_BACK
sleep 5
check "Share"

adb shell am send-trim-memory "$package" RUNNING_CRITICAL
logged "free the caches" || fail "The app did not free its caches."
check "Low memory"
adb shell cat "$log" > "$out/vale-log.txt"
echo "The document picker, the clipboard, the share sheet, and the report of low memory work."

# The provider accepts only the system. The shell is root here.
documents="content://$package.documents"
adb shell content query --uri "$documents/root" | tee "$out/files.txt"
grep -q 'title=Vale' "$out/files.txt" || fail "The Files app has no location Vale."
adb shell content query --uri "$documents/document/root/children" | tee "$out/files.txt"
grep -q 'document_id=vale-log.txt' "$out/files.txt" || fail "The location does not show the log."
world="$(sed -n 's/.*document_id=\([^,]*\.gpkg\),.*/\1/p' "$out/files.txt" | head -n 1)"
[ -n "$world" ] || fail "The location does not show the world."
uri="$documents/document/$(echo "$world" | sed 's/ /%20/g')"
adb exec-out content read --uri "$uri" > "$out/copy.gpkg"
python3 -c 'import sqlite3, sys; print(sqlite3.connect(sys.argv[1]).execute("SELECT name FROM vale_world").fetchone())' "$out/copy.gpkg" ||
    fail "The copy of the open world does not open."
adb shell "echo no | content write --uri $uri" > "$out/write.txt" 2>&1
cat "$out/write.txt"
grep -q 'open in Vale' "$out/write.txt" || fail "The provider did not refuse a write to the open world."

# The menu of the worlds, "About Vale", and "Share log…".
adb shell input tap 72 108
sleep 5
shot 11-menu
adb shell input tap 332 978
sleep 5
shot 12-about
adb shell input tap 1280 952
shared=no
for i in $(seq 12); do
    sleep 5
    if adb shell dumpsys activity activities | grep -q 'ResumedActivity.*Chooser'; then
        shared=yes
        break
    fi
done
shot 13-share-log
[ "$shared" = yes ] || fail "The share sheet did not open."
check "Share log"

# "Show files" is the row below "Share log…". The browser of Android then
# shows the world and the log.
adb shell input keyevent KEYCODE_BACK
sleep 5
adb shell input tap 1280 1048
shown=no
for i in $(seq 12); do
    sleep 5
    adb shell uiautomator dump /sdcard/files.xml > /dev/null 2>&1
    adb shell cat /sdcard/files.xml > "$out/files.xml"
    if grep -q 'documentsui' "$out/files.xml" && grep -q 'vale-log.txt' "$out/files.xml" &&
        grep -qF "$world" "$out/files.xml"; then
        shown=yes
        break
    fi
done
shot 14-files
[ "$shown" = yes ] || fail "The file browser does not show the location Vale."
check "Show files"

adb install -r "$test_apk" || exit 1
adb shell am instrument -w "$package.test/androidx.test.runner.AndroidJUnitRunner" | tee "$out/tests.txt"
grep -q '^OK (' "$out/tests.txt" || fail "The instrumentation tests failed."
echo "The files provider works."

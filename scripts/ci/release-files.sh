#!/bin/sh
# Makes the files of a GitHub Release from the artifacts of `build.yml`.
# The names of the files do not change between releases, so the link to a
# file of the release `latest-main` does not change.
#
# Usage: scripts/ci/release-files.sh ARTIFACTS_DIR OUT_DIR
#   ARTIFACTS_DIR  holds Vale.dmg, vale-app, and vale-app.exe, at any depth
#   OUT_DIR        gets Vale-macos.dmg, Vale-windows.exe, and Vale-linux.tar.gz
set -eu

in="$1"
out="$2"

find_one() {
    found="$(find "$in" -type f -name "$1" | head -n 1)"
    if [ -z "$found" ]; then
        echo "The artifacts have no file $1." >&2
        exit 1
    fi
    echo "$found"
}

mkdir -p "$out"
cp "$(find_one Vale.dmg)" "$out/Vale-macos.dmg"
cp "$(find_one vale-app.exe)" "$out/Vale-windows.exe"
# An artifact does not keep the mode of a file, so the archive sets it.
stage="$(mktemp -d)"
cp "$(find_one vale-app)" "$stage/vale-app"
chmod 755 "$stage/vale-app"
tar -C "$stage" -czf "$out/Vale-linux.tar.gz" vale-app
rm -rf "$stage"
ls -l "$out"

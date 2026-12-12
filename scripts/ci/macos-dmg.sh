#!/bin/sh
# Makes `Vale.dmg` from the release build of `vale-app`. The disk image holds
# `Vale.app` and a link to the Applications folder. If MACOS_SIGN_IDENTITY is
# set to a name or a SHA-1 hash of a signing identity, the script signs the
# app and the disk image with that identity and the hardened runtime. If not,
# the app has an ad-hoc signature.
#
# Usage: scripts/ci/macos-dmg.sh OUT_DIR
set -eu

out="$1"
root="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(cargo metadata --no-deps --format-version 1 --manifest-path "$root/Cargo.toml" |
  jq -r '.packages[] | select(.name == "vale-app") | .version')"
bundle_id="$(sed -n 's/.*PRODUCT_BUNDLE_IDENTIFIER: *//p' "$root/crates/vale-app/ios/project.yml" | head -n 1)"
work="$(mktemp -d)"
app="$work/Vale.app"

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/release/vale-app" "$app/Contents/MacOS/vale-app"

iconset="$work/Vale.iconset"
mkdir "$iconset"
icon="$root/crates/vale-app/ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$icon" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$icon" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Vale.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Vale</string>
  <key>CFBundleDisplayName</key>
  <string>Vale</string>
  <key>CFBundleIdentifier</key>
  <string>$bundle_id</string>
  <key>CFBundleExecutable</key>
  <string>vale-app</string>
  <key>CFBundleIconFile</key>
  <string>Vale</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$version</string>
  <key>CFBundleVersion</key>
  <string>$version</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"

identity="${MACOS_SIGN_IDENTITY:-}"
if [ -n "$identity" ]; then
  codesign --force --options runtime --timestamp --sign "$identity" "$app/Contents/MacOS/vale-app"
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
  codesign --verify --strict --verbose=2 "$app"
else
  codesign --force --deep -s - "$app"
  codesign --verify --verbose "$app"
fi

stage="$work/stage"
mkdir "$stage"
mv "$app" "$stage/"
ln -s /Applications "$stage/Applications"
mkdir -p "$out"
hdiutil create -volname Vale -srcfolder "$stage" -ov -format UDZO "$out/Vale.dmg"
if [ -n "$identity" ]; then
  codesign --force --timestamp --sign "$identity" "$out/Vale.dmg"
  codesign --verify --verbose=2 "$out/Vale.dmg"
fi

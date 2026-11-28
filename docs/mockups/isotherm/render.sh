#!/bin/sh
# Renders each screen of isotherm.html to screens/<name>.png at 2x.
# Usage: ./render.sh [name ...]
set -e
cd "$(dirname "$0")"
DIR=$(pwd)
SCREENS="pad-start pad-new-world pad-empty pad-preview pad-stable pad-layers pad-compare pad-orbit pad-presets pad-change pad-run pad-stale pad-picker pad-export anatomy"
[ $# -gt 0 ] && SCREENS="$*"
mkdir -p screens
for s in $SCREENS; do
  google-chrome --headless --no-sandbox --allow-file-access-from-files --hide-scrollbars \
    --force-device-scale-factor=2 --window-size=1194,834 --virtual-time-budget=2000 \
    --screenshot="$DIR/screens/$s.png" "file://$DIR/isotherm.html#$s" 2>/dev/null
  echo "screens/$s.png"
done

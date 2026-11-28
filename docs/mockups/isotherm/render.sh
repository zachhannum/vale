#!/bin/sh
# Renders the screens of isotherm.html (iPad), phone.html (iPhone), and desktop.html to screens/<name>.png.
# The numbers of assets/*.json are in common.js; gen/sync.py copies them there after gen/fields.py.
# Usage: ./render.sh [name ...]
set -e
cd "$(dirname "$0")"
DIR=$(pwd)
PAD="pad-start pad-new-world pad-empty pad-preview pad-stable pad-layers pad-compare pad-change pad-orbit pad-presets pad-run pad-stale pad-picker pad-export anatomy"
PHONE="phone-start phone-explore phone-planet phone-air phone-layers phone-run phone-collapsed phone-compare"
DESK="desk-start desk-explore desk-preview desk-export"
SCREENS="$PAD $PHONE $DESK"
[ $# -gt 0 ] && SCREENS="$*"
mkdir -p screens
for s in $SCREENS; do
  case $s in
    phone-*) FILE=phone.html; SIZE=393,852; SCALE=3 ;;
    desk-*) FILE=desktop.html; SIZE=1440,900; SCALE=2 ;;
    *) FILE=isotherm.html; SIZE=1194,834; SCALE=2 ;;
  esac
  google-chrome --headless --no-sandbox --allow-file-access-from-files --hide-scrollbars \
    --force-device-scale-factor=$SCALE --window-size=$SIZE --virtual-time-budget=2000 \
    --screenshot="$DIR/screens/$s.png" "file://$DIR/$FILE#$s" 2>/dev/null
  echo "screens/$s.png"
done

#!/bin/sh
# Renders the screens to screens/<page>-<screen>[-<os>].png at a pixel ratio of 2.
# Usage: ./render.sh page#screen[?os=win] ...
set -e
cd "$(dirname "$0")"
DIR=$(pwd)
mkdir -p screens
for s in "$@"; do
  page=${s%%#*}; rest=${s#*#}; screen=${rest%%\?*}
  case $rest in *os=*) os=-${rest##*os=};; *) os=;; esac
  q=; [ -n "$os" ] && q="?os=${os#-}"
  google-chrome --headless --no-sandbox --allow-file-access-from-files --hide-scrollbars \
    --force-device-scale-factor=2 --window-size=1440,900 --virtual-time-budget=3000 \
    --screenshot="$DIR/screens/$page-$screen$os.png" "file://$DIR/$page.html$q#$screen" 2>/dev/null
  echo "screens/$page-$screen$os.png"
done

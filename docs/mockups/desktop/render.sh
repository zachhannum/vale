#!/bin/sh
# Renders the screens to screens/<page>-<screen>[-<os>].png at a pixel ratio of 2.
# Usage: ./render.sh [page#screen[?os=win|linux] ...]
# Without arguments, it renders each screen of index.html.
set -e
[ $# -eq 0 ] && set -- "world#brush" "world#modes" "world#select" "atlas#frame" "start#recent" \
  "world#brush?os=win" "start#recent?os=win" "world#select?os=linux"
cd "$(dirname "$0")"
DIR=$(pwd)
mkdir -p screens
for s in "$@"; do
  page=${s%%#*}; rest=${s#*#}; screen=${rest%%\?*}
  query=; case $rest in *\?*) query=${rest#*\?};; esac
  os=; th=; q=
  for kv in $(echo "$query" | tr '&' ' '); do
    case $kv in os=*) os=-${kv#os=};; theme=*) th=-${kv#theme=};; esac
  done
  [ -n "$query" ] && q="?$query"
  google-chrome --headless --no-sandbox --allow-file-access-from-files --hide-scrollbars \
    --force-device-scale-factor=2 --window-size=1440,900 --virtual-time-budget=3000 \
    --screenshot="$DIR/screens/$page-$screen$os$th.png" "file://$DIR/$page.html$q#$screen" 2>/dev/null
  echo "screens/$page-$screen$os$th.png"
done

#!/bin/sh
# Renders the screens to screens/<page>-<screen>[-<os>]-<theme>.png at a pixel ratio of 2.
# Usage: ./render.sh [page#screen?theme=stone|fog[&os=win|linux] ...]
# Without arguments, it renders each screen of index.html.
set -e
[ $# -eq 0 ] && set -- "world#world?theme=stone" "world#modes?theme=stone" "world#dock?theme=stone" "world#docktab?theme=stone" "world#panels?theme=stone&os=win" \
  "world#select?theme=stone" "world#layer?theme=stone" "atlas#page?theme=stone" "start#recent?theme=stone" \
  "world#world?theme=fog" "world#modes?theme=fog" "world#dock?theme=fog" "world#docktab?theme=fog" \
  "world#select?theme=fog" "world#layer?theme=fog" "atlas#page?theme=fog" "start#recent?theme=fog" \
  "world#world?theme=stone&os=win" "start#recent?theme=stone&os=win" "world#world?theme=fog&os=linux"
cd "$(dirname "$0")"
DIR=$(pwd)
mkdir -p screens
for s in "$@"; do
  page=${s%%#*}; rest=${s#*#}; screen=${rest%%\?*}
  query=; case $rest in *\?*) query=${rest#*\?};; esac
  os=; th=; q=
  for kv in $(echo "$query" | tr '&' ' '); do
    case $kv in os=*) os=-${kv#os=};; set=*|rad=*) os="$os-${kv#*=}";; theme=*) th=-${kv#theme=};; esac
  done
  [ -n "$query" ] && q="?$query"
  google-chrome --headless --no-sandbox --allow-file-access-from-files --hide-scrollbars \
    --force-device-scale-factor=2 --window-size=1440,900 --virtual-time-budget=3000 \
    --screenshot="$DIR/screens/$page-$screen$os$th.png" "file://$DIR/$page.html$q#$screen" 2>/dev/null
  echo "screens/$page-$screen$os$th.png"
done

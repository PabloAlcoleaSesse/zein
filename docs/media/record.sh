#!/bin/sh
# Make all the media of the README. Usage: record.sh [TAPE...]   (default: all the tapes)
# It needs vhs (brew install vhs), the JetBrainsMono Nerd Font, and a release build of zein.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=${ZEIN_MEDIA_WORK:-/tmp/zein-media}
mkdir -p "$work"
"$here/setup-demo.sh" "$work/demo" >/dev/null
export ZEIN_DEMO="$work/demo" ZEIN_BIN="$root/target/release"
cd "$here"
if [ $# -eq 0 ]; then set -- ./*.tape; fi
for tape in "$@"; do
  case "$tape" in *common.tape) continue ;; esac
  echo "recording $tape"
  vhs --quiet "$tape"
done

#!/bin/sh
# Play the scripted session in this terminal, for a screen recording. It uses the demo projects of
# setup-demo.sh and a private config, so nothing of the real config shows. Usage: live-demo.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=${ZEIN_MEDIA_WORK:-/tmp/zein-media}
mkdir -p "$work"
"$here/setup-demo.sh" "$work/demo" >/dev/null
export ZEIN_DEMO="$work/demo" ZEIN_BIN="$root/target/release"
cd "$here"
. ./env.sh
exec python3 -I "$here/live-demo.py"

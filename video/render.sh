#!/usr/bin/env bash
# Renders the BridgeDemo composition to out/bridge-demo.mp4, then evens out
# the voice's loudness. Run prepare.sh first, or this runs it on the default
# take.
#
#   video/render.sh
#
# REMOTION_BROWSER points Remotion at a Chrome headless shell that is already
# installed, instead of downloading one.
set -euo pipefail

cd "$(dirname "$0")"
[[ -s public/demo/demo.json ]] || ./prepare.sh
args=()
if [[ -n "${REMOTION_BROWSER:-}" ]]; then args+=(--browser-executable "$REMOTION_BROWSER"); fi

npx remotion render BridgeDemo out/bridge-demo.raw.mp4 "${args[@]}"
ffmpeg -nostdin -loglevel error -y -i out/bridge-demo.raw.mp4 -c:v copy \
  -af loudnorm=I=-16:TP=-1.5 -c:a aac -b:a 160k -ar 48000 out/bridge-demo.mp4
rm out/bridge-demo.raw.mp4

SECONDS_LONG=$(ffprobe -v error -show_entries format=duration -of csv=p=0 out/bridge-demo.mp4)
echo "video: video/out/bridge-demo.mp4 (${SECONDS_LONG%.*} s)"
if [ "${SECONDS_LONG%.*}" -gt 180 ]; then
  echo "over 3:00: record a shorter take (DEMO_PACE=0.5)" >&2
  exit 1
fi

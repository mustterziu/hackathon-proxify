#!/usr/bin/env bash
# Records docs/demo-script.md as an MP4: starts Bridge on a fresh database,
# drives it in a headless browser with captions, then converts the result.
#
#   scripts/demo/record.sh [OUT_DIR]
#
# Needs node with playwright, and ffmpeg. Set OPENAI_API_KEY or
# ANTHROPIC_API_KEY first to record with AI on; without a key the video
# shows the built-in answers and says so. With a key, it fails without
# writing an MP4 if any answer before the chaos segment fell back. The key
# is read by the server only and never written anywhere.
#
# Narration: set DEMO_VOICE_DIR to a folder made by narrate.sh. The browser
# then waits for each spoken line, and the clips are mixed into the MP4.
set -euo pipefail

cd "$(dirname "$0")/../.."
OUT="${1:-demo-video}"
PORT="${DEMO_PORT:-3123}"
VOICE="${DEMO_VOICE_DIR:-}"
mkdir -p "$OUT"
DB="$(mktemp -d)/demo.db"

cargo build --release --quiet
BRIDGE_ADDR="127.0.0.1:$PORT" BRIDGE_DB="$DB" RUST_LOG=warn ./target/release/bridge &
SERVER=$!
trap 'kill $SERVER 2>/dev/null; rm -rf "$(dirname "$DB")"' EXIT
until curl -fs -o /dev/null "http://127.0.0.1:$PORT/"; do sleep 0.2; done

node scripts/demo/record.cjs "http://127.0.0.1:$PORT" "$OUT"

VIDEO=(-c:v libx264 -preset slow -crf 20 -pix_fmt yuv420p -movflags +faststart)
if [[ -n "$VOICE" && -s "$OUT/timeline.json" ]]; then
  # One input per spoken line, each delayed to the moment it was captioned.
  inputs=() filters="" labels=""
  n=0
  while read -r id at; do
    n=$((n + 1))
    inputs+=(-i "$VOICE/$id.mp3")
    filters+="[$n:a]adelay=delays=$at:all=1[a$n];"
    labels+="[a$n]"
  done < <(jq -r '.[] | "\(.id) \(.at)"' "$OUT/timeline.json")
  ffmpeg -loglevel error -y -i "$OUT/raw.webm" "${inputs[@]}" \
    -filter_complex "${filters}${labels}amix=inputs=$n:normalize=0:dropout_transition=0,loudnorm=I=-16:TP=-1.5[voice]" \
    -map 0:v -map "[voice]" "${VIDEO[@]}" -c:a aac -b:a 160k -ar 48000 "$OUT/bridge-demo.mp4"
else
  ffmpeg -loglevel error -y -i "$OUT/raw.webm" "${VIDEO[@]}" "$OUT/bridge-demo.mp4"
fi
SECONDS_LONG=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT/bridge-demo.mp4")
echo "video: $OUT/bridge-demo.mp4 (${SECONDS_LONG%.*} s)"
if [ "${SECONDS_LONG%.*}" -gt 180 ]; then
  echo "over 3:00: rerun with a lower DEMO_PACE, e.g. DEMO_PACE=0.8" >&2
  exit 1
fi

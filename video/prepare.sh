#!/usr/bin/env bash
# Copies one recorder take into public/demo, where the Remotion composition
# reads it: the screen recording, the spoken-line timeline, the caption text
# and the voice clips.
#
#   video/prepare.sh [TAKE_DIR] [VOICE_DIR]
#
# Make the take first, without burned-in captions and at 1080p:
#
#   DEMO_VOICE_DIR=demo-video/voice DEMO_SCALE=1.5 DEMO_CAPTIONS=off \
#     DEMO_CAPTURE=frames scripts/demo/record.sh demo-video/clean
set -euo pipefail

cd "$(dirname "$0")"
TAKE="${1:-../demo-video/clean}"
VOICE="${2:-../demo-video/voice}"
OUT=public/demo

for f in "$TAKE/raw.webm" "$TAKE/timeline.json" "$VOICE/durations.json"; do
  [[ -s "$f" ]] || { echo "missing $f: record a take first" >&2; exit 1; }
done

rm -rf "$OUT"
mkdir -p "$OUT/voice"
# Remuxing adds the seek index the browser recording lacks.
ffmpeg -nostdin -loglevel error -y -i "$TAKE/raw.webm" -c copy "$OUT/screen.webm"
for id in $(jq -r '.[].id' "$TAKE/timeline.json"); do
  cp "$VOICE/$id.mp3" "$OUT/voice/$id.mp3"
done

SCREEN_MS=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT/screen.webm" | awk '{printf "%d", $1 * 1000}')
node -e '
  const fs = require("fs");
  const [take, voice, out, screenMs] = process.argv.slice(1);
  const timeline = JSON.parse(fs.readFileSync(`${take}/timeline.json`, "utf8"));
  const all = require(require("path").resolve("../scripts/demo/lines.cjs"));
  const spoken = JSON.parse(fs.readFileSync(`${voice}/durations.json`, "utf8"));
  const pointerFile = `${take}/pointer.json`;
  const pointer = fs.existsSync(pointerFile) ? JSON.parse(fs.readFileSync(pointerFile, "utf8")) : [];
  const lines = {}, durations = {};
  for (const { id } of timeline) { lines[id] = all[id]; durations[id] = spoken[id]; }
  fs.writeFileSync(`${out}/demo.json`, JSON.stringify({ lines, durations, timeline, pointer, screenMs: Number(screenMs) }, null, 1));
' "$TAKE" "$VOICE" "$OUT" "$SCREEN_MS"
echo "prepared $OUT: $(jq '.timeline | length' "$OUT/demo.json") lines, screen $((SCREEN_MS / 1000)) s"

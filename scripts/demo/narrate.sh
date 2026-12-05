#!/usr/bin/env bash
# Turns each line in lines.cjs into speech with OpenAI's text-to-speech, and
# writes how long each clip is to durations.json, which record.cjs uses to
# let the voice finish before the next line.
#
#   scripts/demo/narrate.sh [VOICE_DIR]
#
# Needs OPENAI_API_KEY, curl, jq, node and ffprobe. A clip is only made again
# when its text, voice or delivery changes. The speech model sometimes drops
# the end of a line, so each new clip is transcribed and made again (up to
# three tries) unless the transcript has the whole line. The key goes in a
# header to the API and is never written anywhere.
set -euo pipefail

cd "$(dirname "$0")/../.."
DIR="${1:-demo-video/voice}"
VOICE="${DEMO_VOICE:-nova}"
MODEL="${DEMO_TTS_MODEL:-gpt-4o-mini-tts}"
STYLE="${DEMO_VOICE_STYLE:-Sweet, warm and gentle, with a soft smile in the voice. Friendly and encouraging, like a kind mentor showing a friend something she is proud of. Bright and light, relaxed but not slow, with natural short pauses.}"
: "${OPENAI_API_KEY:?set OPENAI_API_KEY to make the narration}"
BASE="${OPENAI_BASE_URL:-https://api.openai.com}"
# Speed-up applied after generation, pitch unchanged.
TEMPO="${DEMO_VOICE_TEMPO:-1.08}"
mkdir -p "$DIR"

# id<TAB>plain text, from the same lines the captions use.
node -e '
  const lines = require("./scripts/demo/lines.cjs");
  for (const [id, html] of Object.entries(lines)) {
    const text = html.replace(/<[^>]+>/g, "").replace(/\s+/g, " ").trim();
    console.log(id + "\t" + text);
  }' > "$DIR/lines.tsv"

# Prints "ok" when the transcript has nearly every word of the line,
# including its last word, which is the one the model tends to drop.
complete() {
  node -e '
    const words = s => s.toLowerCase().replace(/[\u2019\u0027]/g, "").match(/[a-z0-9]+/g) || [];
    const want = words(process.argv[1]), got = words(process.argv[2]);
    const found = want.filter(w => got.includes(w)).length / want.length;
    const last = got.slice(-4).includes(want[want.length - 1]);
    console.log(found >= 0.8 && last ? "ok" : `missing words (${Math.round(found * 100)}% found)`);
  ' "$1" "$2"
}

durations="{}"
while IFS=$'\t' read -r id text; do
  raw="$DIR/$id.raw.mp3"
  clip="$DIR/$id.mp3"
  stamp=$(printf '%s|%s|%s|%s' "$MODEL" "$VOICE" "$STYLE" "$text" | sha256sum | cut -c1-16)
  if [[ ! -s "$raw" || "$(cat "$DIR/$id.stamp" 2>/dev/null)" != "$stamp" ]]; then
    verdict=""
    for try in 1 2 3; do
      jq -n --arg model "$MODEL" --arg voice "$VOICE" --arg input "$text" --arg instructions "$STYLE" \
        '{model: $model, voice: $voice, input: $input, instructions: $instructions, response_format: "mp3"}' |
        curl -sS --fail-with-body -o "$raw" "$BASE/v1/audio/speech" \
          -H "Authorization: Bearer $OPENAI_API_KEY" -H 'Content-Type: application/json' --data-binary @-
      heard=$(curl -sS --fail-with-body "$BASE/v1/audio/transcriptions" -H "Authorization: Bearer $OPENAI_API_KEY" \
        -F model=whisper-1 -F response_format=text -F language=en -F "file=@$raw")
      verdict=$(complete "$text" "$heard")
      [[ "$verdict" == ok ]] && break
      echo "  $id, try $try: $verdict" >&2
    done
    if [[ "$verdict" != ok ]]; then
      rm -f "$raw"
      echo "$id: the speech model kept dropping words; run again or reword the line" >&2
      exit 1
    fi
    echo "$stamp" > "$DIR/$id.stamp"
    echo "made $id"
  fi
  # Trim the silence at both ends, then apply the tempo.
  ffmpeg -nostdin -loglevel error -y -i "$raw" -af "silenceremove=start_periods=1:start_threshold=-45dB,areverse,silenceremove=start_periods=1:start_threshold=-45dB,areverse,atempo=$TEMPO" "$clip"
  ms=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$clip" | awk '{printf "%d", $1 * 1000}')
  durations=$(jq --arg id "$id" --argjson ms "$ms" '. + {($id): $ms}' <<<"$durations")
done < "$DIR/lines.tsv"

echo "$durations" > "$DIR/durations.json"
total=$(jq '[.[]] | add / 1000 | floor' "$DIR/durations.json")
echo "narration: $(jq length "$DIR/durations.json") clips, ${total} s in all (including both AI and no-key lines)"

# Demo video (Remotion)

Edits a recorder take from `scripts/demo/` into the submission video. Title card, the screen recording in a browser frame, a chapter bar for the five capabilities, captions, voice, and a closing card. Everything shown on screen is a real run of Bridge; Remotion only frames it.

1. Record a take with AI on, narration, no burned-in captions, at 1080p and 30 fps straight from Chromium (from the repository root):

   ```bash
   OPENAI_API_KEY=... scripts/demo/narrate.sh demo-video/voice
   ```

   ```bash
   OPENAI_API_KEY=... BRIDGE_MODEL=gpt-4.1 DEMO_VOICE_DIR=demo-video/voice DEMO_SCALE=1.5 DEMO_CAPTIONS=off DEMO_CAPTURE=frames scripts/demo/record.sh demo-video/clean
   ```

2. Copy it in, preview, render (from `video/`):

   ```bash
   npm i && ./prepare.sh
   ```

   ```bash
   npm run dev
   ```

   ```bash
   ./render.sh
   ```

The result is `video/out/bridge-demo.mp4`. The cut follows the take: the intro line plays over the title card, the outro line over the closing card, and every other line starts where the recorder showed it (`src/data.ts`). The recording has no mouse pointer, so the recorder logs each click and `src/Cursor.tsx` draws one gliding to it.

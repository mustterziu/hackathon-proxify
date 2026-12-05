# Demo video script (3 minutes)

Record with `OPENAI_API_KEY` or `ANTHROPIC_API_KEY` set, on a fresh database (`BRIDGE_DB=demo.db`), browser at 1280 px wide. The top bar should say **AI on**. Do one dry run first so the step notes are cached and load instantly.

The judges score three things: the five capabilities on screen, idiomatic code, and how the agent feature behaves, including when the LLM fails. Extensions only break ties, and only count if they appear in the video, so each one is named out loud below (marked **Ext**).

The bio to paste:

> I'm Ana. Eight years of Java and Spring Boot, mostly REST services on PostgreSQL. Some Docker and Kotlin. I want to move to backend work in Go.

| Time | Screen | What to show | What to say |
|---|---|---|---|
| 0:00–0:10 | Home | The one-line pitch and the four steps under it. | "Bridge starts from what you already know and builds the shortest honest path to what you want next. It's written in Rust." |
| 0:10–0:35 | New learner | Paste the bio, click **Draft my profile**. Point at the AI badge, the levels, years and evidence column, the goal filled in from "I want to move to Go". Pick the role **Backend Engineer (Go)**, click **Build my path**. | "**Skill profile**: skills, levels, experience and a goal. The agent drafts it from a bio and quotes its evidence; nothing is saved until I review it." |
| 0:35–1:00 | Plan tab | **Gap analysis**: click × on one gap, then **put back**, then add a skill. **Learning path**: the green "thanks to Java (L5)" savings, the **skippable** tags, the finish date, the **Finish sooner** chips. | "**Gap analysis** starts from the skill graph; I can remove or add skills. **Learning path**: one step per level, prerequisites first, each with a time estimate. **Ext**: what I already know carries over, so these steps are shorter or skippable. **Ext**: bigger daily budgets, with the date each one reaches." |
| 1:00–1:30 | Step page | The note. Click **Compare with the built-in answer**: AI note on the left, built-in on the right. | "**Agent feature**: this is what the model changes. Same step: on the left, advice built on Ana's Java background; on the right, what everyone gets without a model." |
| 1:30–1:55 | Quiz, result | **Close comparison**, **Check what I know**, answer, show the 2/3 result and **Next up**. | "**Progress check**: three questions written for this step, graded by the agent. Pass two and the step is done with proof, and Bridge tells me what comes next." |
| 1:55–2:15 | Move step | On a later step, **Move this step**, reason "my team starts a Go service next week": verdict and facts line. Then pick an option under **Not possible**: blocked. | "**Ext**: I can reorder, and the agent argues back with the real cost. The hard rules are code, not the model's opinion." |
| 2:15–2:30 | Profile tab, Plan | **Profile & goal**: change the goal to "Build a CLI tool in Rust" (**In my words**). Back on Plan: the **What changed** card. Then **Skip a day** twice: "behind plan" and the catch-up. | "**Progress check**, when the path changes: what was added, dropped, and finished but kept. **Ext**: a goal in my own words, with skills outside the graph. **Ext**: a missed day just moves the plan, with an optional catch-up." |
| 2:30–2:55 | Agent page | Chaos to **overloaded**, open a new step: **Built-in** badge, still a useful note. Back on `/agent`: the attempts (retry, then fallback), the breaker opening after three failures. | "**When the LLM fails**: a time budget, one retry, a repair round for bad JSON, a circuit breaker, then a built-in answer. Never an error page, and the badge always says which one you got. **Ext**: this chaos switch breaks the model on purpose; and Bridge runs on Claude or OpenAI." |
| 2:55–3:00 | Agent page | Chaos back to **off**. | "Bridge. Go beyond your stack, starting from where you are." |

Backup if the API is slow during recording: run without a key. Every screen still works and shows **Built-in**, and the home page explains what a key would add. The compare view needs a key, so skip it in that case.

## Recording it automatically

`scripts/demo/record.sh` plays this script in a headless browser and writes `demo-video/bridge-demo.mp4`, with the lines from `scripts/demo/lines.cjs` as on-screen captions. It starts Bridge on a fresh database, so your own data isn't touched, and fails if the video runs over 3:00 (`DEMO_PACE=0.8` speeds up the pauses).

```bash
OPENAI_API_KEY=... BRIDGE_MODEL=gpt-4.1 scripts/demo/record.sh
```

With a key, it also reads Bridge's call journal before the chaos segment. If any answer up to that point fell back to its built-in version, it names the task and the reason and writes no MP4, so the video never shows built-in answers under AI captions.

It needs Node with Playwright and Chromium (`npm install --no-save playwright && npx playwright install chromium`) and ffmpeg. Without a key it still records, skips the AI-only comparison, and says in the captions that every answer is built-in.

The graded check uses questions the model writes on the spot, so the recorder answers from a small bank of Go-versus-Java answers picked by keyword. It logs the questions and the score; a take where the grader says "not yet" still records, with a caption that says so.

### Narration

`scripts/demo/narrate.sh` reads the same lines out loud with OpenAI text-to-speech (voice `nova` with a warm delivery by default; `DEMO_VOICE` and `DEMO_VOICE_STYLE` change them), trims the silence and speeds each clip up a little. The speech model sometimes drops the end of a line, so each new clip is transcribed and made again until it has every word. Point the recorder at the folder and it waits for each line to finish before moving on, then mixes the voice into the MP4:

```bash
OPENAI_API_KEY=... scripts/demo/narrate.sh demo-video/voice
```

```bash
OPENAI_API_KEY=... BRIDGE_MODEL=gpt-4.1 DEMO_VOICE_DIR=demo-video/voice scripts/demo/record.sh demo-video/ai
```

A clip is only made again when its text or voice changes. The voice is synthetic; say so in the video description.

### Final edit

`video/` is a Remotion project that turns a take into the submission video: a title card, the recording in a browser frame with a chapter bar for the five capabilities, captions, the voice, and a closing card. Record the take with `DEMO_SCALE=1.5 DEMO_CAPTIONS=off DEMO_CAPTURE=frames` so it's a sharp 1080p at 30 fps without burned-in captions, then run `video/prepare.sh` and `video/render.sh`. Details in `video/README.md`.

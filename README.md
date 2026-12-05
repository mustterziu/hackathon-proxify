# Bridge

Bridge turns what a developer already knows into a short, honest path to what they want to learn next: a role, a stack, or a project described in their own words. It works out the gap, orders the steps, estimates each one in minutes, and fits the whole thing into the time they actually have each day. Steps you can carry over from a related skill get shorter, and the ones you probably know already are marked as skippable: prove it with a quick check instead of studying.

Built for the Proxify "Go beyond your stack" hackathon.

**Stack:** Rust 2024 (axum, askama, rusqlite, reqwest, tokio). **LLM:** Anthropic Claude (Messages API) or OpenAI (Chat Completions API), whichever key you set.

![The plan for the demo learner: today's step with the time saved by TypeScript, the finish date and faster budgets, the learning path with skippable steps, and the gap analysis with the reason for each gap.](docs/img/plan.png)

*The demo learner's plan, with no API key set: gaps, path, estimates and dates come from the skill graph, not from the model.*

## For judges: where to look

| What is scored | Where it shows |
|---|---|
| **The five capabilities** | The table under [What it does](#what-it-does), and `docs/demo-script.md` for the video. |
| **Idiomatic Rust** | A pure domain core with no I/O (`src/domain/`), errors as `thiserror` enums, the model behind one `LlmClient` trait, templates checked at compile time. `Cargo.toml` forbids `unsafe` and turns on clippy's pedantic lints; the few exceptions carry `#[expect(..., reason = "...")]` next to the code. CI runs fmt, clippy with `-D warnings`, rustdoc and 116 tests. |
| **The agent feature, including failure** | Every AI answer has an **AI** or **Built-in** badge. On a step, **Compare with the built-in answer** shows both side by side. `/agent` has the call journal, the circuit breaker and a chaos switch that breaks the model on purpose. See [How failure is handled](#how-failure-is-handled). |
| **Extensions** | Listed in the work log's *About your build* table, each tied to a decision. |

## Run it

You need [rustup](https://rustup.rs). `rust-toolchain.toml` pins Rust 1.100.1, and rustup installs it on the first build.

```bash
cargo run
```

Open http://localhost:3000 and click **Try it with a demo learner**. That's the fastest way to see everything.

The service runs without an API key. Every agent feature then uses its built-in answer, marked **Built-in** in the UI. To use Claude:

```bash
ANTHROPIC_API_KEY=... cargo run
```

Or OpenAI:

```bash
OPENAI_API_KEY=... cargo run
```

Keys are read at startup and never logged or stored. The top bar shows **AI on**, **AI paused** (the circuit breaker is open) or **AI off**, and the **Agent** page shows which provider and model are in use.

### With and without a key

The plan never needs a model: gaps, path order, time estimates, schedule and progress come from the skill graph and give the same answer every time. A key adds the parts that need reading and writing. The home and Agent pages show this table too.

| | Without a key | With a key |
|---|---|---|
| Profile from a bio | Finds skill names and years by keyword | Reads the whole text, judges levels, quotes the evidence |
| Goal in your own words | Matches skills it recognises | Turns any sentence into skills and target levels |
| Step guidance | A general plan for the level | Advice built on what you already know |
| Checks | Self-check: tick what's true | Written questions, graded with feedback |
| Moving a step | Rule check and a rule-of-thumb opinion | Rule check and an answer to your reason |
| Path changes | A plain list of what changed | A short note on why |

| Variable | Default | What it does |
|---|---|---|
| `ANTHROPIC_API_KEY` | unset | Turns on the agent features with Claude. |
| `OPENAI_API_KEY` | unset | Turns on the agent features with OpenAI. |
| `BRIDGE_PROVIDER` | first key found | `anthropic` or `openai`, when both keys are set. |
| `OPENAI_BASE_URL` | `https://api.openai.com` | Any OpenAI-compatible server: a proxy, Azure, or a local model. |
| `BRIDGE_MODEL` | `claude-opus-5-5` or `gpt-5-mini` | Model for every agent call, for the chosen provider. |
| `BRIDGE_ADDR` | `127.0.0.1:3000` | Where the server listens. |
| `BRIDGE_DB` | `bridge.db` | SQLite file. Created on first run. |
| `BRIDGE_LLM_TIMEOUT_SECS` | `30` | Time budget for each model attempt. |
| `BRIDGE_REFUSAL_FALLBACK` | on | Claude only. Set to `off` if your account doesn't have the server-side refusal fallback beta. |

Tests never call the real API:

```bash
cargo test
```

## What it does

| Capability | Where to see it |
|---|---|
| **Skill profile** | **New learner**: paste a bio and the agent drafts your skills with levels, years and the words it based them on. You review and edit before saving. Or fill the table by hand. |
| **Gap analysis** | Learner **Plan** tab, **Gap analysis**: what the goal needs, what you have, and why each gap is there ("goal", "needed for Kubernetes"). Take gaps off, put them back, or add your own. |
| **Learning path with time estimates** | **Plan** tab, **Learning path**: one step per level, prerequisites first, each with minutes. When a related skill transfers, the saving is shown ("−3 h thanks to TypeScript (L4)"). |
| **Progress check** | Open a step and click **Check what I know**: three questions written for that step, graded by the agent. Pass two and the step is done with the score as proof, and Bridge names the next step. You can also log study time. When the path changes, a **What changed** card lists what was added, dropped, and finished but kept. |
| **Agent feature** | Every page that uses the model shows an **AI** or **Built-in** badge with the reason. On a step page, **Compare with the built-in answer** puts the model's note next to the one you'd get without it. `/agent` shows each call, its attempts, the circuit breaker, and the chaos switch. |

Things worth trying:

- **Move a step earlier.** Bridge checks the hard rules first (you can't put Golang L4 before L1). If the move is allowed, the agent argues for or against it with the actual numbers: what gets pushed back and by how long.
- **Skip a day.** The demo clock in the top bar moves time forward. The finish date moves, the page says how far behind you are, and suggests a few extra minutes a day for a week. Nothing turns red.
- **Manage a learner.** The **Profile & goal** tab holds name, summary, daily minutes, skills and goal, plus **Reset progress** and **Delete learner**. Home cards link straight to it.
- **Finish sooner.** Under today's step, Bridge offers bigger daily budgets with the date each one reaches.
- **Change the goal** (Profile & goal tab). The path is rebuilt and a "What changed" card explains the difference, including finished work that no longer counts toward the goal.
- **Type a goal in your own words**, like "build a CLI tool in Rust". Skills that aren't in the starter graph (Rust is one) are added as custom skills, with transfer from what you know.
- **Break the model.** On `/agent`, pick timeout, overloaded, garbage or wrong_shape, then use the app. Every feature keeps working on its fallback.

## How failure is handled

Every model call goes through one gateway (`src/agent/gateway.rs`). Each feature is an `AgentTask` with a prompt, a JSON schema, a validator and a fallback. The gateway:

1. gives each attempt a fixed time budget and does not retry after a timeout, because the learner has already waited;
2. retries once on 429, 5xx, 529 and dropped connections;
3. when the answer doesn't parse or fails validation, sends the validator's message back to the model for one repair round;
4. opens a circuit breaker for 60 seconds after three calls in a row hit an outage (timeouts, 429, 5xx, network or HTTP errors), so a dead API costs nothing. A bad answer doesn't count: the API is up, so only that call falls back and the other features keep the model;
5. otherwise returns the task's fallback, which is always a useful answer: rule-based notes, a self-check instead of a graded quiz, a keyword scan of your bio.

Model output is never trusted: skill names are checked against the graph, levels are clamped, list lengths are capped, and anything that doesn't fit is rejected and repaired or replaced. Every result carries its source, which the UI shows as a badge.

## JSON API

| Method | Path | |
|---|---|---|
| GET | `/api/skills` | The skill graph. |
| GET | `/api/roles` | Role templates. |
| GET, POST | `/api/learners` | List, or create from `{name, skills: [{name, level, years}], goal: {kind: "role" \| "stack" \| "text", ...}}`. |
| GET | `/api/learners/{id}` | Profile, gaps, path, schedule and progress. |
| POST | `/api/learners/{id}/steps/{key}/complete` | Mark a step done, optionally with `{correct, total}`. |
| POST | `/api/intake` | `{bio}` in, a draft profile and its source out. |
| GET | `/api/agent` | Gateway status and call journal. |
| PUT | `/api/agent/chaos` | `{mode}`: `off`, `timeout`, `overloaded`, `garbage`, `wrong_shape`. |

## Layout

```
src/domain/   pure logic: skill graph, gaps, path planner, schedule, progress. No I/O.
src/agent/    LLM clients (Claude, OpenAI), scripted fake, chaos wrapper, gateway, agent tasks.
src/store.rs  SQLite: one JSON document per learner, plus a cache of agent notes.
src/app.rs    application services the handlers call.
src/web/      axum routes, view models, JSON API.
templates/    askama templates (checked at compile time).
data/         skills.json from the starter kit, plus our roles and transfer groups.
tests/web.rs  end-to-end tests through the router.
```

The domain layer doesn't know the agent exists. The agent layer sits on top and can only add to what the domain produces, which is why everything still works when the model doesn't.

## How it was built

Bridge was built with Claude Code. The agent instructions are in [`CLAUDE.md`](CLAUDE.md), decisions and the reasons behind them in [`.worklog/README.md`](.worklog/README.md), and redacted session logs in [`.worklog/sessions/`](.worklog/sessions/).

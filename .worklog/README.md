# Work log

Decisions that shaped Bridge, and why. Each one has an ID, and every commit that carries a decision out ends with a `Decision: Dn` trailer: `git log --grep="Decision: D4" --oneline` lists the commits for D4, and `git log --oneline -- .worklog/README.md` shows this file growing day by day.

## About your build

| | |
|---|---|
| Stack you built in | Rust (axum, askama, rusqlite, reqwest, tokio) |
| Interface (API, CLI, UI, other) | Server-rendered web UI plus a JSON API |
| Coding agent(s) and model(s) | Claude Code (cloud sessions) |
| LLM used in the agent feature | Anthropic Claude via the Messages API, or OpenAI via Chat Completions (provider and model chosen at startup) |
| Extensions built, if any | What you can skip (transfer credit, D4); an agent that argues about step order (D2); missed days and a demo clock (D5); a chaos switch for LLM failures (D8); goals in free text, with skills outside the starter graph; a second LLM provider (D11); a with/without-AI table (D12) and side-by-side view on each step (D14); finish-sooner budgets; learner management |

## Decisions

### D1. Build in Rust rather than Elixir
- **When:** day 1
- **Area:** stack
- **Context:** My distance is far, so the allowed stacks are Rust and Elixir. Judges score how idiomatic the code is and how the agent feature behaves when an LLM call fails.
- **Options considered:** Rust with axum; Elixir with Phoenix LiveView.
- **Choice:** Rust.
- **Why:** LiveView and OTP supervision are a great fit for failure handling, but the toolchain wasn't in my environment and I'd be learning OTP idioms and LiveView at the same time. Rust's `Result` and enums make every LLM failure mode a value the compiler forces me to handle, which is exactly the thing being scored. One `cargo run` also makes it easy for judges to start. Trade-off: slower compile loop and more ceremony around async and shared state.
- **Agent's role:** I gave the agent the two allowed stacks and the scoring rules and left the pick to it. It chose Rust for the reasons above.
- **Commits:** d943b45
- **Looking back:** Right call. The payoff showed in D15: `is_outage` is an exhaustive match, so a new error variant can't build until it's classified. The cost was compile time, mostly felt while re-recording the demo, not in the code.

### D2. Deterministic core, agent on top, never the other way round
- **When:** day 1
- **Area:** architecture
- **Context:** The service must keep working when the LLM call fails, and scoring checks exactly that. An LLM that owns the plan can't fall back to anything.
- **Options considered:** (a) the LLM builds the whole path through tool calls over the graph; (b) pure functions build gaps, path, schedule and progress from the skill graph, and the LLM adds judgement on top: bio intake, "what you can skip" notes, quizzes, arguing about order.
- **Choice:** (b). Every agent call returns `Outcome<T>`: the value plus where it came from (agent or fallback, and why).
- **Why:** The core is testable without a network and always gives an answer. The agent makes that answer personal, but can never leave the user without one. Trade-off: the LLM can't invent structure the graph doesn't have, so custom skills need an explicit path into the graph.
- **Agent's role:** the agent proposed the split after reading the scoring rules, which name LLM failure handling explicitly. I asked it to aim for a winning entry; it read that as "optimise for what is scored".
- **Commits:** d943b45
- **Looking back:** It held for the whole build. In the final recording, with the model broken on purpose, every screen still answered, and the free-text goal worked because the model only proposes skills and the graph decides.

### D3. Parents are prerequisites, and one step is one level
- **When:** day 1
- **Area:** data, domain model
- **Context:** `skills.json` only has names and parent links. Gap analysis and the path need prerequisites, levels and time estimates that the graph doesn't have.
- **Options considered:** (a) hand-write a prerequisite list per skill; (b) treat the parent link as "learn the basics of the parent first"; (c) ask the LLM for prerequisites at runtime.
- **Choice:** (b). A goal skill pulls in every ancestor at level 2 (Beginner). The path has one step per missing level, so "Golang 1 → 4" is four steps. Estimates come from a fixed table (2, 6, 15, 30, 60 hours to reach levels 1 to 5), scaled down for child skills because they build on the parent.
- **Why:** it uses the graph we were given, stays deterministic, and needs no extra data entry. Per-level steps keep each step small enough to check and give progress a fine grain. Trade-off: some parent links are odd as prerequisites (Kotlin's parent is Android), and the hour table is a rough guess, not research.
- **Agent's role:** the agent proposed per-level steps. The tests it wrote caught two bugs in its own dependency code (level 1 depending on itself, and prerequisites not following a reordered step), which it fixed before the first commit of this code.
- **Commits:** 5e3b420
- **Looking back:** Per-level steps worked: each one is small enough for a three-question check. The odd parent links are still there; a short file of prerequisite overrides would be the next fix.

### D4. "What you can skip" comes from curated transfer groups
- **When:** day 1
- **Area:** domain model
- **Context:** One of the challenge's prompts is a tool that tells you what to skip because you already know it from another language. The graph has no notion of "similar skills".
- **Options considered:** (a) siblings in the graph count as similar; (b) a small hand-written file of transfer groups (relational databases, component UI frameworks, server web frameworks and so on); (c) ask the LLM every time.
- **Choice:** (b) for the numbers, with the LLM adding the details on top (D2). Knowing a related skill at level 4 halves the effort for steps up to level 4, and makes levels 1 and 2 "skippable": prove it with a quick check instead of studying.
- **Why:** siblings in this graph are too mixed to mean anything (JavaScript's children include TypeScript, Jest and JSON). A data file is easy to review and keeps estimates stable between runs. Trade-off: the groups are my judgement and only cover skills in the graph, so custom skills carry their own `related` list.
- **Agent's role:** the agent drafted the groups and split languages into typed and dynamic groups, so that knowing one language doesn't discount every other one.
- **Commits:** 5e3b420
- **Looking back:** The most visible idea in the demo: "−1 h thanks to Java (L4)" explains transfer in one glance. The groups need review whenever the graph grows.

### D5. The schedule always starts from today
- **When:** day 1
- **Area:** domain model
- **Context:** The path has to fit into a short daily slot, like the 20 minutes before standup, and still work after a missed day.
- **Options considered:** (a) assign steps to fixed calendar dates and mark missed ones overdue; (b) recompute the schedule from today on every view and compare the finish date with the one the learner last saw.
- **Choice:** (b). A missed day moves the finish date, shown as "behind by N days", with an optional catch-up of a few extra minutes a day for a week. Nothing turns red and nothing needs rescheduling.
- **Why:** overdue lists punish exactly the people who are already struggling to find time. Recomputing is cheap because the schedule is a pure function. Trade-off: no fixed calendar commitments.
- **Agent's role:** the agent suggested the baseline comparison so "behind" has a precise meaning.
- **Commits:** 5e3b420
- **Looking back:** It reads as help, not a warning: "2 days behind plan" with an optional catch-up. The demo clock was essential, since a missed day can't otherwise be shown in three minutes.

### D6. One gateway owns every LLM call, with a fixed failure policy
- **When:** day 1
- **Area:** agent feature, reliability
- **Context:** Scoring looks at how the agent feature behaves when an LLM call fails. Six features call the model; handling failure six different ways would be fragile and hard to show.
- **Options considered:** (a) handle errors in each handler; (b) an `AgentTask` trait (prompt, schema, validator, fallback) run by one `Agent` gateway.
- **Choice:** (b). The policy: a 30 s budget per attempt; one retry for transient errors (429, 5xx, 529, dropped connection); no retry after a timeout, because the learner has already waited; one repair round when the answer doesn't parse or validate, with the validator's message sent back to the model; a circuit breaker that opens after 3 failed calls and tries again after 60 s; then the task's fallback. Every call lands in a journal shown on the status page, and every result carries an `Outcome` source the UI shows as a badge.
- **Why:** each new feature gets the same guarantees for free, and the gateway is tested once with a scripted client (retry, repair, timeout, breaker open and recovery, refusal, missing key). Trade-off: a little more ceremony per feature, since each needs its own fallback.
- **Agent's role:** the agent designed the trait and wrote the gateway tests before wiring it into handlers.
- **Commits:** daf05ff
- **Looking back:** Paid off twice: the seventh task (the note on a changed path) needed no failure code of its own, and when the breaker rule was wrong (D15) the fix was in one place.

### D7. A small typed HTTP client instead of an SDK, with structured outputs
- **When:** day 1
- **Area:** agent feature, dependencies
- **Context:** Anthropic has no official Rust SDK. Community crates exist but lag behind the API.
- **Options considered:** a community crate; about 150 lines over `reqwest`.
- **Choice:** our own client behind the `LlmClient` trait. It requests JSON through the API's structured output format and still validates everything locally, because skill names, levels and list lengths are domain rules the schema can't express. The key is read from `ANTHROPIC_API_KEY`, and `Debug` is hand-written so it can't be logged.
- **Why:** the surface we need is one endpoint. Owning it means we map every status code and stop reason to an `LlmError` variant ourselves. Trade-off: we track API changes by hand.
- **Agent's role:** the agent read the current API reference for the request shape and error codes before writing the client.
- **Commits:** daf05ff
- **Looking back:** Fine for one endpoint per provider. The real work was keeping strict-schema rules straight across two providers (D11), not the HTTP code.

### D8. A chaos switch, so failure handling is shown and not just claimed
- **When:** day 1
- **Area:** agent feature, demo
- **Context:** The demo has to show what happens when an LLM call fails, and real failures don't happen on cue.
- **Options considered:** unplug the network during the recording; mock failures only in tests; a runtime switch that wraps the real client.
- **Choice:** a `Chaos` client wrapper with modes: timeout, 529 overloaded, broken JSON, wrong-shaped JSON. It's switched from the UI or the API and applies to every task.
- **Why:** each mode exercises a different branch of the gateway (no retry, retry, repair round, validation), and the same wrapper is used in the gateway tests. Trade-off: a debug feature lives in the production binary, clearly labelled.
- **Agent's role:** the agent proposed this after mapping the scoring rules to what a 3-minute video can show.
- **Commits:** daf05ff
- **Looking back:** The most useful demo tool: the failure segment in the video is real, not staged, and the same wrapper drives the gateway tests.

### D9. One JSON document per learner in SQLite
- **When:** day 1
- **Area:** data
- **Context:** A learner is a profile (skills, goal, overrides, custom skills) plus a journey (completions, sessions, preferred order, last change). It's always read and written as a whole.
- **Options considered:** (a) normalised tables for skills, steps and sessions; (b) one JSON document per learner in SQLite; (c) JSON files on disk.
- **Choice:** (b), plus a `notes` table caching agent-written step notes. Queries run on tokio's blocking pool behind a small `Store` type, with versioned migrations.
- **Why:** the domain types already serialise with serde, so storage stays a thin layer and the schema can evolve with `#[serde(default)]`. SQLite gives atomic writes and needs no server for judges. Trade-off: no querying across learners, which nothing needs. Only agent answers are cached, never fallbacks, so the next visit retries the agent.
- **Agent's role:** the agent proposed the document model after checking that no feature needs cross-learner queries.
- **Commits:** e8de98d
- **Looking back:** No regrets: the learner document changed several times with `#[serde(default)]`, and the database never needed a second migration.

### D10. Server-rendered pages, with the source of every AI answer on screen
- **When:** day 1
- **Area:** interface, agent feature
- **Context:** Judges need to see the five capabilities in a 3-minute video and run the service themselves. A separate frontend would double the build and the setup.
- **Options considered:** (a) a JSON API plus a single-page app; (b) askama templates rendered by axum, plus a small JSON API over the same app layer; (c) a CLI.
- **Choice:** (b). Pages are plain HTML forms with no JavaScript. Every agent answer carries a badge, "AI" or "Built-in", with the reason on hover, and `/agent` shows the call journal, the breaker and the chaos switch. A demo clock ("Skip a day") shows what a missed day does without waiting a day. The stylesheet is compiled into the binary, so `cargo run` works from any directory.
- **Why:** templates are checked at compile time, so a renamed field breaks the build instead of a page. The badge makes failure handling visible on every screen, not only on the status page. Trade-off: no live updates; each action is a full page load, which is fast enough here.
- **Agent's role:** the agent built the pages, then looked at them in a headless browser. That pass caught a weak keyword fallback for bios ("I want to learn Go" read as Go experience), which it fixed with tests.
- **Commits:** 10b3fdd
- **Looking back:** Right for a short demo: every screen is a real page a script can drive, and the badge does the explaining. Smooth page changes came later from CSS view transitions, still without a framework.

### D11. OpenAI as a second provider, behind the same trait
- **When:** day 1
- **Area:** agent feature, dependencies
- **Context:** I have OpenAI keys as well as Anthropic ones, and wanted to be able to run the agent features on either.
- **Options considered:** (a) Claude only; (b) a second client that implements the existing `LlmClient` trait; (c) a multi-provider crate.
- **Choice:** (b). `OpenAiClient` calls Chat Completions with strict JSON-schema output. The provider is picked at startup: `BRIDGE_PROVIDER`, or whichever key is set, Anthropic first. A 429 for an empty quota maps to a non-retryable error, because retrying can't help; a plain 429 stays a retryable rate limit.
- **Why:** D2 and D6 put every provider detail behind one trait, so the gateway, the tasks, their validators and fallbacks, and the chaos switch needed no change. The new client is tested against a local stand-in server. Trade-off: two request shapes to keep up to date, and prompts are tuned on one model and only checked on the other.
- **Agent's role:** I asked for the OpenAI option. The agent checked that every task schema meets strict mode's rules, and made the client drop strict mode for a schema that doesn't, so a future task can't turn into a permanent fallback.
- **Commits:** f7aad4e
- **Looking back:** It mattered more than planned: the demo video runs on OpenAI. Meeting strict mode's rules (closed schemas, every field required) took more care than the client itself.

### D12. Learner management in a second tab, and saying plainly what AI adds
- **When:** day 1, after a full audit in a browser
- **Area:** interface
- **Context:** Learners could be created but not renamed, reset or deleted except from a crowded sidebar. The plan page held 21 steps, eight forms and the schedule at once. People running Bridge without a key could not tell which answers came from a model and what they were missing.
- **Options considered:** (a) a separate admin page listing learners with edit and delete; (b) two tabs per learner, "Plan" for daily use and "Profile & goal" for everything you change rarely; (c) modal dialogs on the plan page.
- **Choice:** (b). The profile tab holds details, skills, goal, reset progress and delete (each behind a confirm). Home cards link to both tabs. The plan folds finished steps and everything past the next eight, and offers "finish sooner" budgets with their dates. A panel on the home and agent pages compares each feature with and without a key, and the top bar shows AI on, paused or off. A 20-line script shows a "working…" bar when an agent call takes over 400 ms; pages still work without it.
- **Why:** management sits one click from the learner it belongs to, with no new page type to learn, and the daily screen gets shorter. The comparison is honest about the fallbacks instead of hiding them. Trade-off: this reverses D10's "no JavaScript", for a script that only adds feedback. Model text is still escaped; only backticks become `<code>`.
- **Agent's role:** the agent walked every page in a headless browser on desktop and phone, with a fake OpenAI server and with no key, and listed the problems. I asked for a way to manage learners that didn't make the app heavier; the agent proposed the tabs.
- **Commits:** b224944
- **Looking back:** The tabs kept the plan short enough to show in a few scrolls, and the with/without-AI panel answers the first question anyone running without a key asks.

### D13. Clippy's pedantic lints on, with reasons in the code
- **When:** day 1, final audit against the judging rules
- **Area:** tooling, code quality
- **Context:** Judges score how idiomatic the code is. Default clippy was clean, but the pedantic group found 133 warnings, mostly `as` casts that could truncate and missing `#[must_use]`.
- **Options considered:** (a) default clippy only; (b) pedantic as warnings, allowing whole lints in `Cargo.toml`; (c) pedantic, with crate-wide allows only for four lints that don't fit an app, and `#[expect(..., reason)]` on single items.
- **Choice:** (c). `unsafe` is forbidden. Casts became `try_from` or saturating helpers; the few safe casts say why next to the code. `learner_page` went from 218 lines to helpers. CI also builds the docs with warnings as errors. The first push failed CI: an unpinned "stable" had moved to 1.100, whose clippy adds lints. `rust-toolchain.toml` now pins 1.100.1 for CI and local builds alike.
- **Why:** `#[expect]` fails the build once the reason no longer applies, so an exception can't quietly outlive its cause. Trade-off: some ceremony around casts that were in practice safe.
- **Agent's role:** I asked for a final audit against the scoring rules. The agent measured the pedantic warnings, proposed (c), and wrote the convention into `CLAUDE.md` so later sessions keep it.
- **Commits:** 5c07024, 555ea75
- **Looking back:** Worth it: the pedantic pass found casts that could really truncate, and after the one CI break from a moving "stable", the pinned toolchain kept CI and local builds in step.

### D14. Show the AI and the built-in answer side by side
- **When:** day 1, final audit
- **Area:** agent feature, interface
- **Context:** The brief asks to show how the LLM changes the experience. Badges said where an answer came from, but not what was different.
- **Options considered:** (a) describe the difference in the README; (b) a toggle on the step page that renders the fallback for the same step next to the model's note.
- **Choice:** (b). The step note's fallback is built from the same inputs as the prompt, so the comparison is fair and costs no extra model call. After a step is done, Bridge now says what comes next, on the plan and on the result page.
- **Why:** one screen in the video shows the agent's value directly. Trade-off: one more query parameter on the step page.
- **Agent's role:** the agent proposed it while mapping each scoring criterion to a screen, and checked both views in a browser.
- **Commits:** 5c07024
- **Looking back:** The clearest ten seconds of the video: the model's value is shown, not claimed.

### D15. Only an outage opens the circuit breaker
- **When:** day 2
- **Area:** agent feature, failure handling
- **Context:** A test of the demo recorder, against a stand-in API that sent bad JSON for one task (the note on a changed path), showed three bad answers opening the breaker, so the next step note fell back too while the API was answering fine. A captioned video would have hidden that.
- **Options considered:** (a) keep counting every failed call; (b) one breaker per task; (c) count only outages (timeouts, network errors, 429, 5xx and other HTTP errors), and treat any answer, even a bad one, as proof the API is up.
- **Choice:** (c), through an exhaustive `LlmError::is_outage`, so a new error variant can't compile until it's classified. The recorder now reads the call journal before the chaos segment, and with AI on it writes no MP4 if any answer fell back.
- **Why:** the breaker is there so a dead API costs nothing. A bad answer already gets a repair round and its own fallback. With seven per-task counters, a dead API could take 21 failed calls to notice instead of three. Trade-off: a model that answers every task badly is still called, at most twice per request.
- **Agent's role:** I asked for another audit against the judging rules. The agent found this with a test of its own recorder, proposed (c), ran both cases against the stand-in, and deleted those test videos: only real model answers go in the demo.
- **Commits:** ea4ad3a, ee4caab
- **Looking back:** This should have been the rule from day 1. Counting bad answers as outages looked safe in unit tests and only showed up against a realistic API, which is a good argument for testing the demo itself.

### D16. Hooks enforce the brief's rules, not just the instructions
- **When:** day 2
- **Area:** agent setup
- **Context:** The rules that would disqualify or hurt the entry (keep git history, never commit a secret, stay on main) lived only as sentences in `CLAUDE.md`. An agent can miss a sentence after a long session or a summary; nothing stopped it.
- **Options considered:** (a) keep relying on `CLAUDE.md`; (b) a git pre-commit hook, which can't see force pushes or rebases; (c) Claude Code hooks: a `PreToolUse` guard on every shell command, and `rustfmt` after every edit.
- **Choice:** (c). `guard-git.sh` blocks force pushes, rebases, amends, new branches, forced adds and staging `.env` or database files, and tells the agent why. `rustfmt.sh` formats each Rust file the agent writes. `test-guard.sh` checks 21 commands it must block or allow, and runs in CI.
- **Why:** a hook runs every time, however long the session. Trade-off: it reads commands as text, so an unusual spelling could slip past; the instructions and review still back it up.
- **Agent's role:** I asked for the jury's view of the entry. The agent noticed the rules had no enforcement, wrote the hooks and their tests, and kept the allowed list to the commands this project uses every day.
- **Commits:** 0546bc7
- **Looking back:** Cheap insurance: it never got in the way of normal work, and the CI test keeps the block list honest.

## Anything else

The demo video is a script, not a screen capture by hand: `scripts/demo/record.sh` drives a real run of Bridge in a browser, refuses to write a video if any answer before the chaos segment came from a fallback, and `video/` (Remotion) adds the frame, chapters, captions and cursor. The narration is an AI voice, generated from the same lines as the captions and checked by transcription. Session logs, with private details removed, are in `.worklog/sessions/`.

# Bridge: agent instructions

Bridge is a Rust web service that turns a developer's current skills and a goal (a role, a project or a new stack) into a personal learning path. Built for the Proxify "Go beyond your stack" hackathon.

## Commands

- `cargo run` starts the server on http://localhost:3000 (`BRIDGE_ADDR` to change).
- `cargo test` runs unit and integration tests. They never call the real LLM.
- `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` must pass before every commit. Clippy's pedantic group is on in `Cargo.toml`. To silence a lint, put `#[expect(lint, reason = "...")]` on the smallest item that needs it; don't add crate-wide allows.

## Layout

- `src/domain/`: pure logic. Skill graph, profiles, gap analysis, path planning, schedule, progress. No I/O, no async, no LLM. Everything here is unit tested.
- `src/agent/`: the LLM layer. `LlmClient` trait, the Anthropic and OpenAI HTTP clients, a scripted fake, the chaos wrapper, and the `Agent` gateway (timeout, retry, schema validation, repair, circuit breaker, fallback). Each feature is an `AgentTask` with a prompt, a JSON schema, a validator and a deterministic fallback.
- `src/store.rs`: SQLite persistence (profiles as JSON documents).
- `src/web/`: axum routes. `api.rs` is JSON; `pages/` is the HTML UI, one module per area (askama templates in `templates/`).
- `data/`: the starter kit's `skills.json`, plus role templates and transfer groups we wrote.

## Rules

- The domain layer never depends on `agent` or `web`. The agent layer may read domain types.
- Every agent call goes through `Agent::run` and returns `Outcome<T>`. Never call `LlmClient` directly from a handler.
- Every `AgentTask` needs a fallback that produces a useful answer without the LLM, and a test that the fallback is used when the client fails.
- LLM output is untrusted: validate skill IDs against the graph, clamp levels, and reject anything that doesn't fit.
- No secrets in the repo, logs or database. API keys come only from `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` at runtime and are never logged.
- Prefer `thiserror` enums for errors in library code, `anyhow` only in `main`.
- Numeric conversions use `try_from` or a saturating helper, not `as`, unless an `#[expect]` explains why the cast is safe.

## Git

- Work on `main` only; don't create branches. Commits are authored by the repository owner (`mustterziu`), set in the local git config, with no agent attribution lines.
- Never rewrite, squash or force-push `main`.
- `.claude/hooks/guard-git.sh` enforces these rules and blocks committing `.env` files or databases; `.claude/hooks/rustfmt.sh` formats every Rust file you edit. If the guard blocks a command, change the approach; don't work around the hook.

## Decision log

`.worklog/README.md` records decisions D1, D2, ... Add the entry in the same commit as the first code that carries it out, and end each such commit with a `Decision: Dn` trailer line. Never squash, rebase or force-push.

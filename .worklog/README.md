# Work log

Decisions that shaped Bridge, and why. Each one has an ID, and every commit that carries a decision out ends with a `Decision: Dn` trailer.

```
git log --grep="Decision: D4" --oneline
git log --oneline -- .worklog/README.md
```

## About your build

| | |
|---|---|
| Stack you built in | Rust (axum, askama, rusqlite, reqwest, tokio) |
| Interface (API, CLI, UI, other) | Server-rendered web UI plus a JSON API |
| Coding agent(s) and model(s) | Claude Code (cloud sessions) |
| LLM used in the agent feature | Anthropic Claude via the Messages API (model configurable with `BRIDGE_MODEL`) |
| Extensions built, if any | Filled in as they land |

## Decisions

### D1. Build in Rust rather than Elixir

- **When:** day 1
- **Area:** stack
- **Context:** My distance is far, so the allowed stacks are Rust and Elixir. Judges score how idiomatic the code is and how the agent feature behaves when an LLM call fails.
- **Options considered:** Rust with axum; Elixir with Phoenix LiveView.
- **Choice:** Rust.
- **Why:** LiveView and OTP supervision are a great fit for failure handling, but the toolchain wasn't in my environment and I'd be learning OTP idioms and LiveView at the same time. Rust's `Result` and enums make every LLM failure mode a value the compiler forces me to handle, which is exactly the thing being scored. One `cargo run` also makes it easy for judges to start. Trade-off: slower compile loop and more ceremony around async and shared state.
- **Agent's role:** I gave the agent the two allowed stacks and the scoring rules. It compared them and recommended Rust; I agreed.
- **Commits:** see `git log --grep="Decision: D1"`
- **Looking back:** _to fill in at the end_

### D2. Deterministic core, agent on top, never the other way round

- **When:** day 1
- **Area:** architecture
- **Context:** The service must keep working when the LLM call fails, and scoring checks exactly that. An LLM that owns the plan can't fall back to anything.
- **Options considered:** (a) the LLM builds the whole path through tool calls over the graph; (b) pure functions build gaps, path, schedule and progress from the skill graph, and the LLM adds judgement on top: bio intake, "what you can skip" notes, quizzes, arguing about order.
- **Choice:** (b). Every agent call returns `Outcome<T>`: the value plus where it came from (agent or fallback, and why).
- **Why:** The core is testable without a network and always gives an answer. The agent makes that answer personal, but can never leave the user without one. Trade-off: the LLM can't invent structure the graph doesn't have, so custom skills need an explicit path into the graph.
- **Agent's role:** The agent proposed the split after I asked it to optimise for the failure-handling criterion.
- **Commits:** see `git log --grep="Decision: D2"`
- **Looking back:** _to fill in at the end_

## Anything else

_Filled in at the end._

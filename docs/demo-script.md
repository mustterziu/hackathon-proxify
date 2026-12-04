# Demo video script (3 minutes)

Record with `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` set (the top bar should say **AI on**), on a fresh database (`BRIDGE_DB=demo.db`), browser at 1280 px wide. Open each step page once before recording so the agent notes are cached and load instantly.

The bio to paste:

> I'm Ana. Eight years of Java and Spring Boot, mostly REST services on PostgreSQL. Some Docker and Kotlin. I want to move to backend work in Go.

| Time | Screen | What to show | What to say |
|---|---|---|---|
| 0:00–0:15 | Home | The one-line pitch on the page. | "Bridge starts from what you already know and builds the shortest honest path to what you want next. It's written in Rust." |
| 0:15–0:45 | New learner | Paste the bio, click **Draft my profile**. Point at the AI badge, the levels, the evidence column, the goal filled in from "I want to move to Go". Pick the role **Backend Engineer (Go)**, click **Build my path**. | "**Skill profile.** The agent reads the bio and drafts skills with levels and the words it based them on. Nothing is saved until I review it." |
| 0:45–1:15 | Plan tab | **Gap analysis** panel (click × on one gap, then **put back**), then **Learning path**: the green "thanks to Java (L5)" savings, the skippable tags, the finish date at 20 minutes a day. | "**Gap analysis**: what the role needs, what Ana has, and why each gap is there. **Learning path**: one step per level, prerequisites first, each with a time estimate. Java knowledge carries over, so Go steps are shorter, and the first two are skippable." |
| 1:15–1:45 | Step page, then quiz | The note: what to skim, what's new, a 20-minute first session. Click **Check what I know**, answer, show the 2/3 result. | "**Progress check.** Each step has a note written for Ana's background. Three questions, graded by the agent. Pass two and the step is done, with the score as proof." |
| 1:45–2:10 | Move step | On a later step, **Move this step** before the first one, reason "my team starts a Go service next week". Show the verdict and the facts line. Then open Golang L4, **Move this step**, and pick Golang L2 from the **Not possible** group: blocked, because L4 needs L2 and L3 first. | "I can reorder, but Bridge argues back with the real cost. The hard rules are code, not the model's opinion." |
| 2:10–2:25 | Top bar, Profile tab | Click **Skip a day** twice. Show "behind plan" and the catch-up suggestion. Flick to **Profile & goal** to show edit, reset and delete. | "Miss a day and the plan just starts again from today, with an optional catch-up. Everything about the learner is editable in one tab." |
| 2:25–2:55 | Agent page | Turn chaos to **overloaded**, open a new step: **Built-in** badge, still a useful note. Back on `/agent`: the attempts (retry, then fallback), the breaker opening after three failures. | "**Agent feature, and what happens when it fails.** Every call goes through one gateway: time budget, one retry, a repair round for bad JSON, a circuit breaker, then a built-in answer. The badge always tells you which one you got." |
| 2:55–3:00 | Agent page | Set chaos back to **off**. | "Bridge. Go beyond your stack, starting from where you are." |

Backup if the API is slow during recording: run without a key. Every screen still works and shows **Built-in**, which makes the failure-handling part of the story stronger, not weaker.

# Session logs

Logs of the Claude Code sessions that built Bridge, one file per session, converted from the raw `.jsonl` transcripts with `scripts/export_session.py`.

Each log keeps what I typed, what the agent answered, every command it ran, the files it wrote (path and size; the contents are in git), and the start of each tool result. It leaves out system context, the model's private reasoning and memory-tool contents.

Redacted: email addresses, account, session and request IDs, hashes, tokens, and local paths (`<repo>`, `<home>`, `<tmp>`). The script redacts before it shortens anything, so a cut can't leave half an address behind. Every export is checked with a search for addresses, IDs and paths before it is committed.

Logs are re-exported as a session goes on, so the last export of a session is the complete one.

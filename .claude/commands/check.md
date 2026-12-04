---
description: Run the full pre-commit check (fmt, clippy, tests) and summarise failures
---

Run these in order from the repository root and stop at the first failure:

1. `cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test`
4. `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`

If something fails, show the first error with its file and line, explain the cause in one or two sentences, and propose the smallest fix. Do not commit.

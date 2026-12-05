#!/usr/bin/env bash
# PostToolUse hook for Edit and Write: formats a Rust file as soon as the
# agent changes it, so `cargo fmt --check` in CI never fails on its edits.
set -uo pipefail

command -v jq >/dev/null || exit 0
file=$(jq -r '.tool_input.file_path // empty')
[[ "$file" == *.rs && -f "$file" ]] || exit 0
rustfmt --edition 2024 --quiet "$file" 2>/dev/null || true
exit 0

#!/usr/bin/env bash
# Tests guard-git.sh: what it must block (exit 2) and what it must allow
# (exit 0). Runs in CI.
set -uo pipefail
cd "$(dirname "$0")"

failures=0
check() {
  local want=$1 cmd=$2 got
  printf '%s' "$cmd" | jq -Rs '{tool_input: {command: .}}' | ./guard-git.sh >/dev/null 2>&1
  got=$?
  if [[ "$got" != "$want" ]]; then
    echo "FAIL: expected exit $want, got $got: $cmd"
    failures=$((failures + 1))
  fi
}

# History stays as it is.
check 2 'git push --force origin main'
check 2 'git push -f'
check 2 'cargo test && git push --force-with-lease'
check 2 'git push origin +main'
check 2 'git rebase -i HEAD~3'
check 2 'git commit --amend --no-edit'
check 2 'git filter-branch --all'
# Main only.
check 2 'git checkout -b feature'
check 2 'git switch -c feature'
# No keys or data in the repo.
check 2 'git add -f bridge.db'
check 2 'git add .env'
check 2 'git add demo.db-wal'

# Everyday commands go through.
check 0 'git push -u origin main'
check 0 'git add -A src/web CLAUDE.md'
check 0 'git add docs/img/plan.png .worklog/README.md'
check 0 'git commit -q -m "Explain why history is never rebased"'
check 0 $'git commit -q -F - <<EOF\nKeep history: no force pushes\n\nDecision: D16\nEOF'
check 0 'git log --oneline -3'
check 0 'git checkout main'
check 0 'git fetch -q origin main && git merge --no-edit FETCH_HEAD'
check 0 'cargo test'

if ((failures)); then
  echo "$failures guard check(s) failed"
  exit 1
fi
echo "guard-git: all checks pass"

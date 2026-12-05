#!/usr/bin/env bash
# PreToolUse hook for Bash: refuses the git commands the hackathon rules
# forbid, so the rules hold even when an instruction is forgotten.
#   - rewriting history (force push, rebase, amend, filter-branch)
#   - leaving main (new branches)
#   - committing secrets or data (.env files, SQLite databases, forced adds)
# Exit 2 blocks the call and shows the reason to the agent.
set -euo pipefail

if ! command -v jq >/dev/null; then
  echo "guard-git: jq is not installed, so git commands are not checked" >&2
  exit 0
fi
cmd=$(jq -r '.tool_input.command // empty')
[[ "$cmd" == *git* ]] || exit 0

block() {
  echo "Blocked by .claude/hooks/guard-git.sh: $1" >&2
  exit 2
}

# One git invocation per line, so `a && git b` is checked as `git b`.
while IFS= read -r part; do
  [[ "$part" =~ (^|[[:space:]])git[[:space:]] ]] || continue
  case "$part" in
    *" push"*)
      if [[ "$part" =~ [[:space:]](-f|--force|--force-with-lease|--force-if-includes)([[:space:]=]|$) ||
            "$part" =~ [[:space:]]\+[[:alnum:]_/.-]+ ]]; then
        block "force pushes rewrite history. The rules say: never squash, rebase or force-push."
      fi ;;
  esac
  [[ "$part" =~ [[:space:]](rebase|filter-branch|filter-repo)([[:space:]]|$) ]] &&
    block "this rewrites history. The rules say: never squash, rebase or force-push."
  [[ "$part" =~ [[:space:]]commit[[:space:]].*--amend ]] &&
    block "--amend rewrites a commit. Make a new commit instead."
  [[ "$part" =~ [[:space:]](checkout[[:space:]]+-[bB]|switch[[:space:]]+(-c|-C|--create))([[:space:]]|$) ]] &&
    block "work stays on main. Don't create branches."
  if [[ "$part" =~ [[:space:]]add[[:space:]] ]]; then
    [[ "$part" =~ [[:space:]](-f|--force)([[:space:]]|$) ]] &&
      block "a forced add skips .gitignore, which keeps keys and databases out of the repo."
    [[ "$part" =~ (^|[[:space:]/])\.env|\.db([-.[:space:]]|$) ]] &&
      block "never commit .env files or databases: no keys or stored data in the repo."
  fi
done < <(printf '%s\n' "$cmd" | sed -E 's/(&&|\|\||;|\|)/\n/g')

exit 0

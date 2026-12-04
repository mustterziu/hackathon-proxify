#!/usr/bin/env python3
"""Turn a Claude Code session transcript (.jsonl) into a readable, redacted
Markdown log for the submission.

    python3 scripts/export_session.py SESSION.jsonl > .worklog/sessions/NAME.md

Kept: what the user typed, what the agent said, every tool call (commands in
full, file writes as path and size), and the start of each tool result.
Dropped: system context, model reasoning, memory-tool contents and images.
Redacted: email addresses, IDs (UUIDs, session and request IDs, hashes),
tokens and keys, and local paths. Text is redacted before it is shortened,
so a cut can't leave half an address behind. Extra private words (a real
name, say) go in EXPORT_REDACT as a comma-separated list, so they are never
written into this file:

    EXPORT_REDACT="word1,word2" python3 scripts/export_session.py ...
"""

import json
import os
import re
import sys

RESULT_CHARS = 700
COMMAND_CHARS = 2500

REDACTIONS = [
    # Secrets first, so nothing below half-matches them.
    (re.compile(r"\bsk-[A-Za-z0-9_-]{6,}"), "<secret>"),
    (re.compile(r"\b(?:ghp|gho|ghu|ghs|github_pat)_[A-Za-z0-9_]+"), "<secret>"),
    (re.compile(r"(?i)(api[_-]?key|token|password)(\s*[=:]\s*)[^\s'\"]{8,}"), r"\1\2<secret>"),
    (re.compile(r"[\w.+*-]+@[\w-]+(?:\.[\w-]+)+"), "<email>"),
    (re.compile(r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b", re.I), "<id>"),
    (re.compile(r"\bsession_[A-Za-z0-9]+"), "<session>"),
    (re.compile(r"\b(?:req|msg|toolu|trig|env)_[A-Za-z0-9]+"), "<id>"),
    (re.compile(r"\b[0-9a-f]{32,}\b"), "<hash>"),
    (re.compile(r"/tmp/claude-\d+/s/\d+/scratchpad"), "<scratch>"),
    (re.compile(r"/tmp/claude-\d+[^\s'\"`)]*"), "<tmp>"),
    (re.compile(r"/root/\.claude[^\s'\"`)]*"), "<agent-home>"),
    (re.compile(r"/home/user/proxify-hackathon"), "<repo>"),
    (re.compile(r"/root/\.cargo"), "<cargo>"),
    (re.compile(r"/home/user|/root"), "<home>"),
]

# Wrappers the harness adds around messages. Their content is system
# context, not something the user typed.
DROP_BLOCKS = re.compile(
    r"<(system-reminder|user_memory_snapshot|command-[a-z-]+|local-command-[a-z]+)\b[^>]*>.*?</\1>",
    re.S,
)
PASTED = re.compile(r"</?pasted_content[^>]*>")

SILENT_TOOLS = ("mcp__memory__", "TaskCreate", "TaskUpdate", "ToolSearch")


EXTRA = [
    re.compile(re.escape(word.strip()), re.I)
    for word in os.environ.get("EXPORT_REDACT", "").split(",")
    if word.strip()
]


def redact(text: str) -> str:
    # Whole addresses first, then the extra words that may be part of one.
    for pattern, replacement in REDACTIONS:
        text = pattern.sub(replacement, text)
    for word in EXTRA:
        text = word.sub("<redacted>", text)
    return text


def clip(text: str, limit: int) -> str:
    text = redact(text).strip()
    if len(text) <= limit:
        return text
    return text[:limit].rstrip() + f"\n… ({len(text) - limit} more characters)"


def fence(text: str, lang: str = "") -> str:
    ticks = "````" if "```" in text else "```"
    return f"{ticks}{lang}\n{text}\n{ticks}"


def user_text(content) -> str:
    if isinstance(content, str):
        parts = [content]
    else:
        parts = [b.get("text", "") for b in content if b.get("type") == "text"]
    text = DROP_BLOCKS.sub("", "\n".join(parts))
    return PASTED.sub("", text).strip()


def describe_call(block) -> str:
    name, args = block["name"], block.get("input", {})
    if name == "Bash":
        title = args.get("description", "")
        return f"**Bash**: {title}\n\n" + fence(clip(args.get("command", ""), COMMAND_CHARS), "bash")
    if name == "Write":
        lines = args.get("content", "").count("\n") + 1
        return f"**Write** `{args.get('file_path', '')}` ({lines} lines)"
    if name == "Edit":
        return f"**Edit** `{args.get('file_path', '')}`"
    if name == "Read":
        return f"**Read** `{args.get('file_path', '')}`"
    if name == "AskUserQuestion":
        questions = [q.get("question", "") for q in args.get("questions", [])]
        return "**Asked the user**: " + " / ".join(questions)
    if name.startswith(SILENT_TOOLS):
        return f"**{name}**"
    return f"**{name}**: " + clip(json.dumps(args, ensure_ascii=False), 300)


def describe_result(name: str, block) -> str:
    if name in ("Write", "Edit", "Read") or name.startswith(SILENT_TOOLS):
        return "_error_: " + clip(str(block.get("content")), 300) if block.get("is_error") else ""
    content = block.get("content")
    if isinstance(content, list):
        content = "\n".join(c.get("text", "") for c in content if c.get("type") == "text")
    content = (content or "").strip()
    if not content:
        return ""
    label = "Error" if block.get("is_error") else "Output"
    return f"<details><summary>{label}</summary>\n\n{fence(clip(content, RESULT_CHARS))}\n\n</details>"


def export(path: str) -> str:
    out = ["# Session log", "", "Exported and redacted with `scripts/export_session.py`.", ""]
    calls = {}
    for line in open(path, encoding="utf-8"):
        entry = json.loads(line)
        kind = entry.get("type")
        if kind not in ("user", "assistant") or entry.get("isMeta") or entry.get("isSidechain"):
            continue
        content = entry["message"]["content"]
        stamp = entry.get("timestamp", "")[:16].replace("T", " ")

        if kind == "user" and entry.get("isCompactSummary"):
            out += ["---", "", "_The conversation was compacted here: earlier context was summarised for the agent._", ""]
            continue
        if kind == "user":
            results = [b for b in content if isinstance(b, dict) and b.get("type") == "tool_result"] if isinstance(content, list) else []
            for block in results:
                text = describe_result(calls.get(block.get("tool_use_id"), ""), block)
                if text:
                    out += [text, ""]
            text = user_text(content)
            if text and not results:
                out += [f"## User · {stamp}", "", text, ""]
            continue

        for block in content:
            if block["type"] == "text" and block["text"].strip():
                out += [f"### Agent · {stamp}", "", block["text"].strip(), ""]
            elif block["type"] == "tool_use":
                calls[block["id"]] = block["name"]
                out += [describe_call(block), ""]
    return redact("\n".join(out))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.stdout.write(export(sys.argv[1]))

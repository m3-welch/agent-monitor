#!/usr/bin/env python3
"""Turn a real Claude Code session into a safe test fixture.

Usage:
  python3 -I scripts/sanitize_claude.py <session.jsonl> <out_dir>

Reads <session.jsonl> and, if present, its sibling <session>/subagents/
directory (agent-*.jsonl and agent-*.meta.json). Writes the same layout under
<out_dir>, keeping only structural fields the dashboard needs: record types,
ids, timestamps, tool names, subagent type/description, model names, token
counts and statuses. All prose (prompts, messages, thinking, tool inputs and
outputs) is replaced with "<redacted>", and cwd/branch with fixed values.

Allowlist-based: any field not listed here is dropped, so new fields that
Claude Code adds later are never leaked into fixtures by accident.
"""

import json
import pathlib
import sys

R = "<redacted>"
CWD = "/work/demo"

KEEP_TYPES = {"user", "assistant", "system", "queue-operation", "ai-title"}
TOP_KEYS = {
    "type", "subtype", "uuid", "parentUuid", "timestamp", "sessionId", "agentId",
    "isSidechain", "version", "operation", "sourceToolAssistantUUID", "stopReason",
    "requestedModel",
}
USAGE_KEYS = {
    "input_tokens", "output_tokens", "cache_creation_input_tokens",
    "cache_read_input_tokens",
}
# Tool inputs whose values are safe and useful to keep verbatim.
SUBAGENT_TOOLS = {"Agent", "Task"}
SUBAGENT_INPUT_KEEP = {"subagent_type", "description", "run_in_background"}
AGENT_RESULT_KEEP = {
    "status", "agentId", "agentType", "resolvedModel", "totalDurationMs",
    "totalTokens", "totalToolUseCount", "toolStats",
}
META_KEEP = {
    "agentType", "isBuiltIn", "description", "toolUseId", "spawnDepth",
    "requestShape", "model", "finished",
}


def usage(u):
    return {k: v for k, v in (u or {}).items() if k in USAGE_KEYS and isinstance(v, int)}


def block(b):
    t = b.get("type")
    if t == "text":
        return {"type": "text", "text": R}
    if t == "thinking":
        return {"type": "thinking", "thinking": R}
    if t == "tool_use":
        name = b.get("name")
        inp = b.get("input") or {}
        if name in SUBAGENT_TOOLS:
            inp = {k: (v if k in SUBAGENT_INPUT_KEEP else R) for k, v in inp.items()}
        else:
            inp = {k: R for k in inp}
        return {"type": "tool_use", "id": b.get("id"), "name": name, "input": inp}
    if t == "tool_result":
        out = {"type": "tool_result", "tool_use_id": b.get("tool_use_id"), "content": R}
        if "is_error" in b:
            out["is_error"] = b["is_error"]
        return out
    return {"type": t}


def message(m):
    out = {k: m[k] for k in ("role", "model", "id", "stop_reason") if k in m}
    c = m.get("content")
    out["content"] = [block(b) for b in c] if isinstance(c, list) else R
    if "usage" in m:
        out["usage"] = usage(m["usage"])
    return out


def record(o):
    if o.get("type") not in KEEP_TYPES:
        return None
    out = {k: v for k, v in o.items() if k in TOP_KEYS}
    if "cwd" in o:
        out["cwd"] = CWD
    if "gitBranch" in o:
        out["gitBranch"] = "main"
    if o.get("type") == "ai-title":
        out["aiTitle"] = R
    if isinstance(o.get("message"), dict):
        out["message"] = message(o["message"])
    tur = o.get("toolUseResult")
    if isinstance(tur, dict) and "agentId" in tur:
        out["toolUseResult"] = {k: tur[k] for k in AGENT_RESULT_KEEP if k in tur}
        if "usage" in tur:
            out["toolUseResult"]["usage"] = usage(tur["usage"])
    elif tur is not None:
        out["toolUseResult"] = R
    return out


def sanitize_jsonl(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    kept = 0
    with open(src, encoding="utf-8") as fi, open(dst, "w", encoding="utf-8") as fo:
        for line in fi:
            try:
                o = json.loads(line)
            except json.JSONDecodeError:
                continue
            r = record(o)
            if r is not None:
                fo.write(json.dumps(r, separators=(",", ":")) + "\n")
                kept += 1
    return kept


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    src = pathlib.Path(sys.argv[1])
    out = pathlib.Path(sys.argv[2])
    n = sanitize_jsonl(src, out / src.name)
    print(f"{src.name}: {n} records")
    sub = src.with_suffix("") / "subagents"
    if sub.is_dir():
        for f in sorted(sub.glob("agent-*.jsonl")):
            n = sanitize_jsonl(f, out / src.stem / "subagents" / f.name)
            print(f"subagents/{f.name}: {n} records")
        for f in sorted(sub.glob("agent-*.meta.json")):
            meta = json.loads(f.read_text(encoding="utf-8"))
            dst = out / src.stem / "subagents" / f.name
            dst.write_text(json.dumps({k: meta[k] for k in META_KEEP if k in meta}, indent=2) + "\n")
            print(f"subagents/{f.name}: meta")


if __name__ == "__main__":
    main()

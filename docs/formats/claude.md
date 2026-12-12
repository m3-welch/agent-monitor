# Claude Code session format

**Verified against:** Claude Code **2.1.346**, from a real recorded session
(fixture `tests/fixtures/claude/foreground-subagent/`).
**Confidence:** high for everything marked ✅, open questions at the bottom.

## Files

Data root is `$CLAUDE_CONFIG_DIR`, else `~/.claude`.

```
projects/<encoded-cwd>/
  <session_id>.jsonl                      main agent transcript            ✅
  <session_id>/subagents/
    agent-<agentId>.jsonl                 one transcript per subagent      ✅
    agent-<agentId>.meta.json             subagent metadata sidecar        ✅
    agent-<agentId>.prefix.json           internal; ignore                 ✅
```

`<encoded-cwd>` is the working directory with `/` replaced by `-`
(`/home/user/agent-monitor` → `-home-user-agent-monitor`) ✅. Don't rely on
reversing it: get the path from herdr's integration (`agent_session` kind `path`)
or match the `cwd` field inside records.

Older Claude Code versions wrote subagent records inline in the main file with
`isSidechain: true`. That's still worth handling, but has no fixture yet.

## Records (one JSON object per line)

Common fields on conversation records ✅: `type`, `uuid`, `parentUuid`,
`timestamp` (ISO 8601), `sessionId`, `cwd`, `gitBranch`, `version`,
`isSidechain`. Subagent records add `agentId` ✅.

| `type` | Use | Notes |
| --- | --- | --- |
| `assistant` | Activity | `message.content[]` blocks: `text`, `thinking`, `tool_use` `{id, name, input}`. `message.model`, `message.usage` (`input_tokens`, `output_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`) ✅ |
| `user` | Tool results, prompts | `message.content[]` `tool_result` `{tool_use_id, content, is_error?}`, plus a top-level `toolUseResult` object whose shape depends on the tool ✅ |
| `system` | Lifecycle | `subtype` e.g. `stop_hook_summary` ✅ |
| `queue-operation` | Turn queue | `operation`: `enqueue` / `dequeue` / `remove` ✅ |
| `ai-title` | Session title | `aiTitle` string ✅ — a good main-panel label |
| `last-prompt`, `cost-state`, `attachment`, `data-flow-records`, … | Mostly ignore | `cost-state` has totals (`totalCostUSD`, `totalLinesAdded`, …) ✅, possibly useful later |

Unknown `type`s must be ignored: this session alone had 30+ distinct types.

## Subagents

**Spawn** (in the parent transcript) ✅: an `assistant` `tool_use` block with
`name: "Agent"` (older versions: `"Task"`) and input
`{subagent_type, description, prompt}`.

**Metadata sidecar** `agent-<agentId>.meta.json` ✅:

```json
{
  "agentType": "web-fetch",
  "isBuiltIn": true,
  "description": "Read herdr plugin docs",
  "toolUseId": "toolu_…",        // = id of the parent's Agent tool_use block
  "spawnDepth": 1,               // nesting depth
  "requestShape": "foreground",
  "model": "claude-haiku-5-5",
  "finished": true
}
```

This is the best source for the subagent card: type, description, model,
depth, and done state, without parsing the transcript. `toolUseId` links it to
the parent's spawn.

**Completion** (in the parent transcript) ✅: the `user` record whose
`tool_result.tool_use_id` matches the spawn carries `toolUseResult`:
`status` (`"completed"`), `agentId`, `agentType`, `resolvedModel`,
`totalDurationMs`, `totalTokens`, `totalToolUseCount`, `usage`, and
`toolStats` (`readCount`, `searchCount`, `bashCount`, `editFileCount`,
`linesAdded`, `linesRemoved`, `otherToolCount`).

**Subagent activity** ✅: `agent-<agentId>.jsonl` uses the same record types;
every record has `agentId`.

## Status mapping (proposed)

| Signal | Status |
| --- | --- |
| meta `finished: false`, subagent file written recently | Working |
| meta `finished: true` and parent `toolUseResult.status == "completed"` | Done |
| `tool_result.is_error: true` on the spawn, or a non-`completed` status | Failed |
| Root agent | herdr's `agent_status` (authoritative, includes `blocked`) |

## Open questions (need more recordings)

1. **Background subagents**: the value of `requestShape` (presumably
   `"background"`), and what the parent's immediate `toolUseResult.status` is
   when the spawn returns before the subagent finishes.
2. Possible `toolUseResult.status` values besides `completed` (failed,
   cancelled, killed?).
3. Whether `finished` in the meta file is rewritten live (`false` → `true`)
   or only at the end. This decides whether we watch the meta file or the
   parent transcript for completion.
4. Nested subagents: confirm `spawnDepth: 2` files sit in the same
   `subagents/` directory and how they link to their parent subagent.

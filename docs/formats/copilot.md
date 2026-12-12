# GitHub Copilot CLI session format

**Verified against:** the generated event types in `@github/copilot-sdk`
**1.0.34** (`dist/generated/session-events.d.ts`) and the Copilot CLI
changelog, for Copilot CLI **1.0.125**. **No real recording yet**: there was
no Copilot login in the environment where this was written. The fixture in
`tests/fixtures/copilot/schema-derived/` is hand-written from the schema.

Legend: ✅ confirmed from schema/changelog · ⚠️ assumption, needs a recording.

## Files

Data root is `$COPILOT_HOME`, else `~/.copilot` ✅.

```
session-state/<session_id>/          new format (since 0.0.342)       ✅
  events.jsonl                        one event per line             ⚠️ filename
history-session-state/*.json          legacy, migrated on resume     ✅ (ignore in v1)
```

The changelog confirms `~/.copilot/session-state` for new sessions and that
"session usage metrics … are now persisted to events.jsonl". The exact
`session-state/<id>/events.jsonl` layout is consistent with that but should be
checked against a real session. Sessions also contain other files, e.g. a
`session.db` (per the changelog), which we don't need.

## Event envelope ✅

```json
{"id": "…", "parentId": "…|null", "timestamp": "ISO 8601",
 "type": "tool.execution_start", "data": { … },
 "agentId": "…",          // sub-agent instance id; absent for the main agent
 "ephemeral": true }      // on some types
```

- `parentId` is the **previous event in the session** (a linked chain), not a
  parent agent ✅.
- `agentId` is "Sub-agent instance identifier. Absent for events from the
  root/main agent and session-level events" ✅. This is how activity is
  attributed to subagents.

## Events we use

| `type` | Data fields used |
| --- | --- |
| `session.start` | `sessionId`, `startTime`, `selectedModel`, `copilotVersion`, `context` (cwd/git) ✅ |
| `session.resume`, `session.shutdown`, `session.title_changed`, `session.model_change` | lifecycle / label / model ✅ |
| `user.message` | new turn ✅ |
| `assistant.turn_start` / `assistant.turn_end` | working / idle bracket ✅ |
| `assistant.message` | latest message text ✅ |
| `tool.execution_start` | `toolCallId`, `toolName`, `toolTitle?`, `arguments?`, `parentToolCallId?` ✅ |
| `tool.execution_complete` | `toolCallId`, `success`, `error?`, `fileEdits?` ✅ |
| `permission.requested` / `permission.completed` | blocked on approval ✅ |
| `subagent.started` | `toolCallId` (the spawning tool call), `agentName`, `agentDisplayName`, `agentDescription`, `agentType?`, `executionMode?` ("synchronously or in the background"), `model?`, `parentId?` (spawning sub-agent; absent when the root spawned it) ✅ |
| `subagent.completed` | `toolCallId`, `agentName`, `durationMs?`, `totalTokens?`, `totalToolCalls?`, `cancelled?`, `model?` ✅ |
| `subagent.failed` | as completed, plus `error` ✅ |
| `session.background_tasks_changed` | may help track background subagents ✅ (shape not yet examined) |

Ignore everything else, including all `*_delta` streaming events.

## Status mapping (proposed)

| Signal | Status |
| --- | --- |
| `subagent.started` without a matching end | Working |
| `permission.requested` with that `agentId`, not yet `permission.completed` | Blocked |
| `subagent.completed` (`cancelled` false) | Done |
| `subagent.completed` with `cancelled: true` | Done (shown as cancelled) |
| `subagent.failed` | Failed |
| Root agent | herdr's `agent_status` |

## Open questions (need a real recording)

1. ⚠️ **Linking a subagent's own events to its `subagent.started`.** The
   schema gives `subagent.started.data.toolCallId` and an envelope `agentId`
   on the subagent's activity, but doesn't say whether `subagent.started`
   itself carries the new subagent's `agentId` in its envelope. The fixture
   assumes it does. Fallback: match on `toolCallId`/`parentToolCallId`.
2. ⚠️ Are `ephemeral: true` events (e.g. `session.idle`, `assistant.usage`)
   persisted to `events.jsonl`? Assume **no**; don't depend on them.
3. ⚠️ Exact `executionMode` values (fixture assumes `sync` / `background`).
4. ⚠️ `subagent.started.data.parentId` is a "task-registry ID". Confirm it
   equals the parent subagent's envelope `agentId`.

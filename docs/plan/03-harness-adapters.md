# 03 — Harness detection and adapters

## Adapter trait

```rust
trait HarnessAdapter {
    fn harness(&self) -> Harness;
    /// Find the session log(s) for a root agent.
    fn locate_session(&self, root: &RootAgentInfo) -> Option<SessionLocator>;
    /// Incrementally parse new log data into events.
    fn ingest(&mut self, locator: &SessionLocator, bytes: &[u8]) -> Vec<HarnessEvent>;
}

enum HarnessEvent {
    SessionMeta { model, cwd, started_at },
    Activity { agent: AgentRef, activity: Activity },       // tool call, message, thinking
    SubagentStarted { id, parent, agent_type, description, started_at },
    SubagentFinished { id, outcome: Done | Failed, summary, finished_at },
    Usage { agent: AgentRef, input_tokens, output_tokens }, // when present
}
```

Adapters only parse; the `AgentTree` reducer turns events into nodes.

## Harness detection (in priority order)

1. **herdr's agent kind** — `AgentInfo.agent` is `"claude"` or `"copilot"`.
   This is the normal path inside herdr and needs no guessing.
2. **herdr integration session ref** — `AgentInfo.agent_session` with
   `source = "herdr:claude"` / `"herdr:copilot"`; `kind` is `id` or `path`.
3. **Process info** — `pane.process_info` foreground command name
   (`claude`, `copilot`, `node …/copilot`), for wrapped launches.
4. **Standalone mode** (no herdr) — scan the harness data dirs for recently
   modified sessions; the directory a log lives in identifies the harness.

Unknown kinds still show as root cards with herdr status only (no subagents),
so the dashboard is useful for any herdr agent.

## Mapping a root agent to its session log

- **Exact** (preferred): herdr's integration reports the session id (and for
  Claude the `transcript_path`) on `SessionStart`. Recommend users run
  `herdr integration install claude|copilot`; the dashboard shows a hint when
  it's missing.
- **Heuristic fallback**: match the agent's `cwd` to the harness's per-project
  directory and take the most recently written session whose last write is
  close to the agent's last `working` transition. Flagged in the UI as
  "matched by cwd" so users know it's a best guess. Re-evaluated when the
  harness starts a new session (`/clear`, resume).

## Claude Code

Full reference: [`docs/formats/claude.md`](../formats/claude.md) (verified
from a real Claude Code 2.1.346 session in M0).

Data root: `$CLAUDE_CONFIG_DIR` or `~/.claude`.

- Main transcript `projects/<encoded-cwd>/<session_id>.jsonl`.
- Main-agent activity: `assistant` `tool_use` blocks, matching `tool_result`
  blocks, `message.model`, `message.usage`; `ai-title` gives a session label.
- Subagents (M0 findings, replacing my earlier guesses):
  - Spawn is a `tool_use` named `Agent` (older: `Task`) with
    `{subagent_type, description, prompt}`.
  - Each subagent has `<session_id>/subagents/agent-<id>.jsonl` **and** an
    `agent-<id>.meta.json` sidecar with `agentType`, `description`, `model`,
    `spawnDepth`, `requestShape`, `finished`, and `toolUseId` (links to the
    spawn). The adapter watches the `subagents/` directory and reads the meta
    file first, so cards appear without parsing whole transcripts.
  - Completion: the parent's `tool_result` record has `toolUseResult` with
    `status`, `totalDurationMs`, `totalTokens`, `totalToolUseCount`, `toolStats`.
  - Older versions inline subagent records with `isSidechain: true`; support
    is kept but has no fixture yet.
- Background-subagent details are still open (see the format doc).

## GitHub Copilot CLI

Full reference: [`docs/formats/copilot.md`](../formats/copilot.md) (verified
against the published SDK event schema and CLI changelog in M0; no real
recording yet).

Data root: `$COPILOT_HOME` or `~/.copilot`.

- Sessions in `session-state/<session_id>/` (confirmed), events in
  `events.jsonl` (filename to confirm). Legacy `history-session-state/` is
  ignored in v1.
- Every event has `id`, `parentId` (previous event, not parent agent),
  `timestamp`, `type`, `data`, and `agentId` **only when a subagent emitted
  it**. That one field attributes all tool activity to subagents.
- `subagent.started` (`toolCallId`, `agentName`, `agentDisplayName`,
  `agentDescription`, `executionMode`, `model`, `parentId` for nesting),
  `subagent.completed` (`durationMs`, `totalTokens`, `totalToolCalls`,
  `cancelled`), `subagent.failed` (`error`).
- `permission.requested` with an `agentId` lets us show a **blocked
  subagent**, which Claude Code's logs don't expose.

## Verification spike (first task of implementation)

Done in M0 (see the format docs for what's confirmed and what's open). The
original spike plan was:

1. Run each harness with a task that spawns ≥2 subagents (one background).
2. Capture the real files, sanitize them, and commit as fixtures.
3. Write down the exact event and field names in `docs/formats/claude.md` and
   `docs/formats/copilot.md`, plus the harness version tested.
4. Adjust this doc if anything differs.

The parsers are written to be tolerant: unknown types are ignored, missing
fields degrade the display rather than error, and the tested harness version
is shown in the detail view footer.

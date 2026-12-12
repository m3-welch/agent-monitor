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

Data root: `$CLAUDE_CONFIG_DIR` or `~/.claude`.

- Transcript: `projects/<cwd with / and . replaced by ->/<session_id>.jsonl`,
  one JSON object per line (`type: user|assistant|system|…`, `message`,
  `timestamp`, `uuid`, `parentUuid`, `cwd`, `sessionId`).
- Main-agent activity: `assistant` entries with `tool_use` content blocks
  (tool name + input → "Edit src/foo.rs", "Bash: cargo test"); `tool_result`
  blocks close them and give success/error; text blocks give the latest
  message; `usage` gives tokens; `model` gives the model.
- Subagents:
  - **Spawn**: a `tool_use` of the subagent tool (`Task`, renamed `Agent` in
    newer versions) in the parent, with `subagent_type`, `description`,
    `prompt`. Its `tool_result` marks completion and carries the final report.
  - **Subagent's own activity**: newer versions write each subagent's
    transcript as `projects/<proj>/<session_id>/subagents/agent-<id>.jsonl`;
    older versions inline subagent entries in the main file with
    `isSidechain: true`. Support both.
  - Background subagents: a spawn returns immediately and the agent keeps
    running; completion comes later, so status follows the subagent file,
    not the parent's tool_result.
- Blocked state for root comes from herdr; for subagents we show "waiting
  on permission" only if the log makes it explicit, else `working`.

## GitHub Copilot CLI

Data root: `$COPILOT_HOME` or `~/.copilot`.

- Session state: `session-state/<session_id>/events.jsonl` (older versions
  used `history-session-state/*.json`; detect and support read-only).
- Events are typed (e.g. `session.start`, `user.message`,
  `assistant.message`, `tool.execution_start`, `tool.execution_complete`,
  `subagent.started`, `subagent.completed` / `subagent.failed`), with ids
  linking tool calls and subagents to their parents.
- Subagents (custom agents / task delegation) map to `SubagentStarted` /
  `SubagentFinished`; tool events carrying a parent/subagent id are attributed
  to that subagent.

## Verification spike (first task of implementation)

The Claude Code and Copilot CLI file formats above come from my knowledge of
recent versions, not from docs I could fetch in this session, and both change
often. Milestone 0 (see 05) is to:

1. Run each harness with a task that spawns ≥2 subagents (one background).
2. Capture the real files, sanitize them, and commit as fixtures.
3. Write down the exact event and field names in `docs/formats/claude.md` and
   `docs/formats/copilot.md`, plus the harness version tested.
4. Adjust this doc if anything differs.

The parsers are written to be tolerant: unknown types are ignored, missing
fields degrade the display rather than error, and the tested harness version
is shown in the detail view footer.

# 01 — Architecture

## Tech stack (recommended, see README decision 1)

| Concern | Choice |
| --- | --- |
| Language | Rust (stable, edition 2021) |
| TUI | `ratatui` + `crossterm` backend |
| Concurrency | Plain threads + `std::sync::mpsc` (changed in M1, was `tokio`) |
| File watching | Polling tailer: one `stat` per file per tick (changed in M1, was `notify`) |
| Serialization | `serde`, `serde_json` |
| CLI args | `clap` |
| Testing | ratatui `TestBackend` + `insta` snapshots; fixture JSONL files |

> **M1 change:** no async runtime. The herdr subscription runs on one
> thread and only sends "refresh now" signals; everything else is a
> synchronous `Monitor::refresh()` called on each tick or signal. Polling a
> handful of log files every 500 ms costs microseconds, and this avoids two
> heavy dependencies and file-watcher platform quirks. The crate is split into
> a library (`src/lib.rs`) and a thin binary so integration tests can use it.

## Process model

One long-lived process per dashboard pane. herdr starts it via the `[[panes]]`
entrypoint; it exits on `q` or when herdr closes the pane. It must not leave
background processes behind (herdr's plugin docs require this).

```
          ┌──────────────── herdr server ────────────────┐
          │ agent.list / session.snapshot / events.subscribe
          └───────────────┬──────────────────────────────┘
                          │ Unix socket (JSON lines)
┌─────────────────────────▼─────────────────────────────────────────┐
│ agent-monitor                                                      │
│                                                                    │
│  HerdrSource ──┐                                                   │
│                ├──► Msg channel ──► Model (AgentTree) ──► View     │
│  HarnessAdapters (Claude, Copilot)                    (ratatui)    │
│   └─ tail session/transcript files ─┘                   ▲          │
│                                                         │          │
│  Terminal events (keys, mouse, Resize) ─────────────────┘          │
└────────────────────────────────────────────────────────────────────┘
```

Elm-style loop: every input (herdr event, file change, key, resize, tick)
becomes a `Msg`; `update(model, msg)` is pure and unit-testable; `view(model,
area)` renders. Rendering is redraw-on-change plus a 1 s tick for relative
timestamps ("12s ago") and spinners, so idle CPU stays near zero.

## Core data model

```rust
enum Harness { ClaudeCode, CopilotCli, Unknown(String) }

enum Status { Working, Blocked, Idle, Done, Failed, Unknown }

struct AgentNode {
    id: AgentId,                 // herdr pane id for roots; harness id for subagents
    harness: Harness,
    kind: NodeKind,              // Root { pane_id, workspace_id, tab_id } | Subagent { parent }
    label: String,               // herdr name / subagent description / agent type
    status: Status,
    started_at: Option<Instant>,
    updated_at: Instant,
    cwd: Option<PathBuf>,
    model: Option<String>,
    current_activity: Option<Activity>,  // e.g. "Running Bash: cargo test"
    activity_log: RingBuffer<ActivityEvent>, // bounded, e.g. last 500
    stats: Stats,                // tool calls, tokens if available, errors
    children: Vec<AgentId>,
}

struct AgentTree { roots: Vec<AgentId>, nodes: HashMap<AgentId, AgentNode>, main: Option<AgentId> }
```

Status merging rule: for **root** agents herdr's status is authoritative
(it reads the screen and knows `blocked`); the harness log only enriches
activity. For **subagents** the harness log is the only source.

## Module layout

Planned layout below; as built in M1 the data layer is `src/harness/{mod,tail,claude,copilot}.rs`,
`src/session.rs` (reducer), `src/herdr.rs` (client + subscriber), `src/monitor.rs`
(root discovery, session matching, tailing) and `src/dump.rs`.

```
Cargo.toml
herdr-plugin.toml
src/
  main.rs              arg parsing, terminal setup/teardown, panic hook restores terminal
  app.rs               Model, Msg, update()
  herdr/
    client.rs          socket client (JSON lines), CLI fallback via HERDR_BIN_PATH
    context.rs         parse HERDR_PLUGIN_CONTEXT_JSON
    events.rs          subscribe + resync on events_lost
  harness/
    mod.rs             HarnessAdapter trait, detection
    claude.rs          Claude Code adapter
    copilot.rs         Copilot CLI adapter
    tail.rs            shared incremental JSONL tailer (handles truncation/rotation)
  ui/
    layout.rs          breakpoint logic (pure: Rect -> LayoutPlan)
    main_panel.rs      large main-agent card
    subagent_grid.rs   subagent cards / compact list
    detail.rs          focused-agent detail view
    status_bar.rs      key hints, filters, connection state
    theme.rs           colours, ASCII fallback glyphs
tests/
  fixtures/claude/…    recorded transcripts (sanitized)
  fixtures/copilot/…   recorded event logs (sanitized)
  snapshots/           insta render snapshots at several sizes
```

## Error handling and robustness

- Socket unavailable → show "herdr not reachable" banner, retry with backoff;
  harness tailing keeps working.
- `events_lost` from herdr → resubscribe, then reconcile via `session.snapshot`
  (exactly what herdr's docs prescribe).
- Malformed JSONL lines → skip and count; never crash on unknown event types
  (both harnesses evolve quickly).
- Terminal always restored on exit/panic (raw mode off, alt screen left).
- Bounded memory: ring buffers per agent; done subagents older than N minutes
  are compacted to a summary.

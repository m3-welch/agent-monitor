# 05 — Milestones, testing, risks

Each milestone ends in something runnable and reviewable.

## M0 — Format spike & scaffolding
- Cargo project, CI (fmt, clippy, test), `herdr-plugin.toml` with a
  placeholder pane, `herdr plugin link .` works.
- Capture real Claude Code and Copilot CLI sessions with subagents; commit
  sanitized fixtures; write `docs/formats/{claude,copilot}.md`.
- **Exit:** fixtures committed; plan updated where formats differ.
- **Status: done**, with gaps carried into M1: no real Copilot recording
  (fixture is schema-derived) and no Claude background-subagent recording.
  `herdr plugin link .` succeeded on herdr 0.9.5 (plugin enabled with both
  panes); opening the pane inside a running herdr session is still untested.

## M1 — Data layer (no UI)
- herdr client: snapshot, agent list, event subscription with resync.
- Shared JSONL tailer (offsets, truncation, file appearing later).
- Claude and Copilot adapters → `HarnessEvent`s; `AgentTree` reducer.
- `agent-monitor dump --json` debug command prints the live tree.
- **Exit:** fixture-driven tests produce the expected trees; dump works live.
- **Status: done.** `tests/trees.rs` checks both fixtures (incl. nesting,
  background, blocked→failed, usage dedupe). `dump --standalone --watch`
  follows a live Claude Code session. herdr mode is covered by tests against
  a fake herdr socket (agent list, errors, subscription, `events_lost`), not
  yet against a running herdr server.

## M2 — Dashboard MVP
- Main panel + subagent list, wide and narrow layouts, live updates.
- Hide-done toggle, selection, quit, terminal restore on panic.
- **Exit:** usable inside herdr as a split pane for both harnesses.
- **Status: done.** Verified in a real herdr 0.9.5 (in tmux): the plugin
  pane opens as a split, connects to herdr, and with pane `w1:p1` reported
  as a Claude agent it showed this project's live Claude Code session;
  herdr status changes (working → blocked → idle) appeared within 0.7 s.
  Resizing verified live in tmux (150×32 → 90×24 → 50×12 → 30×6 → 150×20).
  Copilot rendering verified with the schema-derived fixture only.
  Not yet seen: a real Copilot CLI session, and the exact (integration-reported)
  session match inside herdr; herdr ignored session reports from a test source,
  so the cwd fallback was used.

## M3 — Resize hardening & detail view
- All breakpoints from 04, hysteresis, truncation, tiny-screen message.
- Detail view with timeline, prompt, result.
- Snapshot tests at 40×8, 60×20, 80×24, 100×30, 120×40, 200×60.
- **Exit:** manual resize drag in herdr shows no panics, flicker, or lost
  selection.
- **Status: done.**
  - **Layout:** tiers wide (≥120), medium (80–119, card grid), narrow (40–79,
    one line per subagent), short (<16 rows: one-line main summary) and too
    small (<40×8). To leave a tier on the way down you must go 2 columns or
    1 row past the threshold, so a pane border dragged back and forth across
    120 or 80 doesn't flip the layout.
  - **Detail view** (`Enter`):
    - Meta line, log path, collapsible prompt (`p`) and result or error (`r`).
    - Chronological timeline with tool errors in red.
    - The timeline follows the newest entry until you scroll; `G` resumes.
    - It replaces the subagent panel when wide and the whole body otherwise.
    - The focused panel has a thick border (`Tab` switches).
  - **Tests:** `tests/render.rs` has insta snapshots of both fixtures at the six
    reference sizes (dashboard and detail). A seeded random walk of 3000
    resizes and key presses checks for no panics and that the selection is
    never lost.
  - **Live check:** a real resize drag in tmux, 150 → 45 columns through both
    breakpoints, plus the detail view, scrolling, prompt/result toggles and
    quit. Checked against this project's live Claude Code session.
  - **Known limitation:** while you're scrolled up in the timeline, new
    activity moves the view by the number of new lines.

## M4 — herdr polish & install
- Main-agent picker, all-agents mode, `g` jump, follow mode.
- `scripts/install.sh`, release workflow with prebuilt binaries + checksums.
- README: install, keybinding, integrations, troubleshooting; `herdr-plugin`
  topic.
- **Exit:** `herdr plugin install m3-welch/agent-monitor` works on a clean
  Linux and macOS machine.
- **Status: done on Linux; macOS install not yet tried.** Release 0.1.2 is published.
  - **Keys:** `a`/`m` opens an agents view. It does the job of both the
    planned picker and all-agents mode, since both would list every root
    agent and let you promote one. `o` jumps to the agent's pane via
    `agent.focus` (the planned `g` key is taken by first/last). `f` follows
    the newest running subagent. `?` shows help.
  - **Install:** `scripts/install.sh` downloads the release asset for this
    OS/CPU (`agent-monitor-X.Y.Z-<target>.tar.gz` plus `.sha256`), verifies
    it, checks the binary runs, and otherwise builds with cargo. Tested against
    a local fake release: good, bad checksum, missing, and no cargo.
    Release tags are plain versions (`0.1.2`, no `v`). A release can be pushed
    as a tag, or published from GitHub's release page (the workflow attaches
    the binaries to it).
    `.github/workflows/release.yml` builds x86_64/aarch64 for Linux (musl) and
    macOS on plain version tags (`X.Y.Z`, no `v`). First run: 0.1.2, all four
    builds green. A fresh `herdr plugin install` then took 1.1 s and used the
    static musl binary (no compile).
  - **Manifest:** `open` / `open-popup` actions for key bindings.
    `min_herdr_version` is 0.9.1, because 0.9.1 makes `agent focus` move
    attached clients.
  - **Live check (herdr 0.9.5, Linux):** `herdr plugin install --yes
    m3-welch/agent-monitor` cloned, built from source (no release yet) and
    registered the plugin in 21 s. The installed pane showed this project's
    live session. The `open` / `open-popup` actions, the agents view and `o`
    (focus moved to `w1:p2`) all worked.
  - **Still open:**
    - Try install on macOS.
    - Add the `herdr-plugin` GitHub topic (a repo setting, not code).
    - Choose a license.

## Testing strategy

| Layer | How |
| --- | --- |
| Parsers | Fixture JSONL → expected `HarnessEvent`s; fuzz-ish tests with truncated/garbled lines |
| Reducer | Event sequences → expected `AgentTree` (incl. background subagents, nesting, out-of-order) |
| Layout | `plan(Rect)` table tests per breakpoint and at each boundary ±1 |
| Rendering | ratatui `TestBackend` + `insta` snapshots at the sizes above, with hide-done on/off and detail open |
| Resize | Property test: random sequence of sizes + key presses never panics and keeps the selected agent id |
| herdr | Mock socket server replaying recorded `session.snapshot` and event streams, incl. `events_lost` |
| Manual | Checklist run in real herdr: split/tab/popup/zoom, drag-resize, both harnesses |

## Risks

| Risk | Mitigation |
| --- | --- |
| Harness log formats change without notice | Tolerant parsers, fixtures per version, harness version shown in UI, quick-patch releases |
| No exact pane→session mapping without herdr integration | Recommend integrations; cwd heuristic flagged in UI |
| Users lack a Rust toolchain at install | Prebuilt binaries in `[[build]]` script |
| Large transcripts (MBs) | Tail from end on attach, only backfill recent N events; ring buffers |
| herdr API changes | Pin `min_herdr_version`; use documented methods only; CLI fallback |
| Copilot subagent support is newer/less documented | M0 spike decides how much subagent detail is feasible; degrade to tool-level activity |

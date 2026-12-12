# 04 — TUI design

## Layout

Two regions: the **main agent panel** (always the largest) and the
**subagent area**. A one-line header and a one-line status/key-hint bar
frame them.

Wide (≥ 120 cols):

```
┌ Agent Monitor ── w1:p1 · claude · ~/src/api ──────────────── ● working 4m12s ┐
│┌ MAIN: reviewer (Claude Code · opus) ───────────────┐┌ Subagents 3 (1 done hidden) ┐│
││ ● working  4m12s   tools 37   tokens 182k          ││ ▸● Explore      1m03s      ││
││                                                    ││   "find auth middleware"   ││
││ Now: Bash  cargo test -p api                       ││   Grep "verify_token"      ││
││                                                    ││ ─────────────────────────  ││
││ Recent                                             ││  ● Plan          22s       ││
││  14:02:11 Edit   src/auth.rs (+12 −3)              ││   "design token refresh"   ││
││  14:02:05 Read   src/middleware.rs                 ││   Read docs/auth.md        ││
││  14:01:58 Agent  Explore "find auth middleware"    ││ ─────────────────────────  ││
││  14:01:40 Msg    "I'll start by locating…"         ││  ◐ general       blocked   ││
││                                                    ││   "run migration"          ││
│└────────────────────────────────────────────────────┘└────────────────────────────┘│
└ ↑↓ select  ⏎ details  h hide done  m main  a all agents  g go to pane  ? help  q ┘
```

- Width split ≈ 62/38; the main panel never drops below 55% of the width.
- Subagent cards show status glyph, type, elapsed, description, and current
  activity line. Cards collapse to one-line rows when there are more than fit.
- Nested subagents (a subagent spawning its own) are indented under their
  parent; collapsed by default beyond depth 2.

## Responsive layout (R3)

Layout is a pure function `fn plan(area: Rect, model: &ViewState) -> LayoutPlan`
so every breakpoint is unit-tested without a terminal.

| Size | Arrangement |
| --- | --- |
| **Wide** ≥ 120×24 | Main left, subagent cards right (above) |
| **Medium** 80–119 cols | Main on top (~60% height), subagents as a horizontal strip of compact cards / one-line rows below |
| **Narrow** 50–79 cols | Main panel full width; subagents as a single-line-per-agent list below (status · name · elapsed), scrollable |
| **Short** < 16 rows | Header + main summary line + subagent list; recent-activity log hidden |
| **Tiny** < 40×8 | Single centred message: "Agent Monitor needs ≥40×8 (now W×H)" |

Rules:
- Handle `Event::Resize` by re-planning and redrawing immediately; never cache
  sizes across frames. herdr pane resizes/zooms/moves and popup clamping all
  arrive as normal resize events.
- Text truncates with `…`, paths middle-truncate (`~/src/…/auth.rs`).
- Scroll positions and selection are kept by agent id, not row index, so they
  survive re-layout.
- Hysteresis of 2 columns at each breakpoint to avoid flicker while dragging.
- Unicode box drawing and glyphs by default; `--ascii` / config fallback.
- Colours via the 16-colour palette so herdr themes apply; status is also
  conveyed by glyph, never colour alone.

## Detail view (R4)

`Enter` on a subagent (or the main panel) opens the detail view: it takes the
subagent area (wide) or the whole body (medium/narrow); `Esc` returns.

```
┌ Explore · "find auth middleware" ───────────────────── ● working 1m03s ┐
│ Parent: reviewer (w1:p1)   Model: haiku   Tools: 14   Tokens: 22k      │
│ Prompt ▾                                                               │
│   Locate where bearer tokens are verified and list call sites…         │
│ Timeline                                                               │
│   14:01:58 start                                                       │
│   14:02:00 Glob   src/**/*.rs                                          │
│   14:02:03 Grep   "verify_token"  → 6 matches                          │
│   14:02:09 Read   src/middleware.rs                                    │
│ Result ▸ (shown when finished)                                         │
└ ↑↓ scroll  tab section  p prompt  r result  o open log  esc back ┘
```

- Sections: header stats, prompt (collapsible), activity timeline (scrollable,
  follows tail until the user scrolls up), final result/summary, errors.
- `o` prints the log file path (and copies it via OSC 52 where supported).

## Filtering (R5)

- `h` toggles **hide done**: hides subagents (and non-main roots in "all
  agents" mode) whose status is `Done`. `Failed` agents stay visible by
  default because they usually need attention (configurable).
- The header shows how many are hidden ("1 done hidden").
- The setting persists in `HERDR_PLUGIN_STATE_DIR/state.json`.
- If the selected agent becomes hidden, selection moves to the nearest
  visible sibling.

## Main agent selection

- Starts as the agent in the focused pane from `HERDR_PLUGIN_CONTEXT_JSON`;
  if that pane has no agent, the most recently active agent in the current
  workspace.
- `a` (or `m`) opens the **agents view**: every root agent herdr knows about,
  grouped by workspace, with status, subagent count and current activity;
  `Enter` promotes one to main. (M4 merged the planned picker and all-agents
  mode into this one view.)
- `o` jumps herdr focus to the main agent's pane (`agent.focus`; subagents share their parent's pane).

## Keys

| Key | Action |
| --- | --- |
| `↑↓` / `jk` | Move selection (detail view: scroll the timeline) |
| `PgUp` / `PgDn` | Detail view: scroll a page |
| `p` / `r` | Detail view: expand/collapse prompt / result (M3) |
| `tab` | Switch focus between main panel and subagent list |
| `Enter` | Open detail view |
| `Esc` | Back / close detail (quits from the dashboard) |
| `h` | Toggle hide done |
| `[` / `]` | Previous / next main agent |
| `a` / `m` | Agents view (M4): every root agent, grouped by workspace; `Enter` makes one main. Replaces the separate picker and all-agents mode. |
| `o` | Focus the main agent's herdr pane (`agent.focus`); in the agents view, the highlighted one (M4) |
| `g` / `G` | First / last subagent; detail view: top / bottom (follow) |
| `f` | Follow mode: auto-select newest active subagent |
| `?` | Help overlay |
| `q` | Quit |

Mouse (when herdr forwards it): click to select, double-click to open detail,
wheel to scroll.

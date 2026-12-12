# agent-monitor — Plan

A herdr plugin that opens a terminal dashboard pane for watching a coding agent
and its subagents, for both **Claude Code** and **GitHub Copilot CLI**.

> Status: **draft for review**. Nothing is implemented yet. Open questions are
> collected in [§ Decisions needed](#decisions-needed) at the bottom.

## Documents

| File | Contents |
| --- | --- |
| [01-architecture.md](01-architecture.md) | Tech stack, process model, data flow, module layout |
| [02-herdr-integration.md](02-herdr-integration.md) | Plugin manifest, install path, herdr APIs used |
| [03-harness-adapters.md](03-harness-adapters.md) | Harness detection; Claude Code and Copilot CLI data sources |
| [04-tui-design.md](04-tui-design.md) | Layouts, resize behaviour, focus/detail view, hide-done, keys |
| [05-milestones.md](05-milestones.md) | Phased delivery, testing strategy, risks |

## Requirements (from the request)

| # | Requirement | Where it's addressed |
| --- | --- | --- |
| R1 | Visual dashboard; main agent is the largest display | 04 § Layout |
| R2 | Subagents visible alongside the main agent | 04 § Layout, 03 § Subagents |
| R3 | First-class window-resize support | 04 § Responsive layout, 05 § Testing |
| R4 | Focus a subagent and see more detail about its activity | 04 § Detail view |
| R5 | Hide "done" agents | 04 § Filtering |
| R6 | Detect the harness; support Claude Code and Copilot CLI | 03 |
| R7 | Installable as a herdr plugin | 02 |

## Background: what herdr gives us (verified against herdr 0.9.5 source/docs)

- A plugin is a directory with `herdr-plugin.toml`. `[[panes]]` entries run any
  argv command inside a **real herdr terminal pane** (`overlay`, `popup`,
  `split`, `tab`, `zoomed`). A full-screen TUI works there like in any terminal,
  and resizes arrive as ordinary terminal resize events.
- `herdr plugin install owner/repo[/subdir]` clones from GitHub, runs optional
  `[[build]]` commands (e.g. `cargo build --release`), and registers the plugin.
  The marketplace lists repos tagged with the `herdr-plugin` topic.
- Plugins get `HERDR_BIN_PATH`, `HERDR_SOCKET_PATH`, `HERDR_PLUGIN_CONTEXT_JSON`
  (focused workspace/tab/pane/agent), `HERDR_PLUGIN_STATE_DIR`, and more.
- The socket API exposes `agent.list` / `session.snapshot` with per-agent
  `agent` kind (`claude`, `copilot`, …), status (`idle`, `working`, `blocked`,
  `done`, `unknown`), `cwd`, and — when herdr's integration hook is installed —
  `agent_session` (the harness session id or transcript path). It also offers
  `events.subscribe` for live `pane.agent_status_changed` etc.
- **herdr does not track subagents.** Subagent activity has to be read from each
  harness's own session logs. That is the core of this plugin's value.

## Scope

In scope for v1:
- One dashboard TUI binary, launched as a herdr plugin pane (and runnable
  standalone outside herdr for development/testing).
- Claude Code and Copilot CLI adapters behind a common trait.
- Live updates (herdr event stream + file tailing), no polling of the screen.
- Linux and macOS.

Out of scope for v1 (candidates for later):
- Controlling agents (sending prompts, approving permissions) — read-only first.
- Other harnesses (Codex, OpenCode, …) — the adapter trait makes them additive.
- Windows (herdr supports it in beta; we'd need named-pipe and path work).
- Token/cost accounting beyond what the logs state directly.

## Decisions needed

Please answer or adjust these before implementation starts; each has a
recommended default that the rest of the plan assumes.

1. **Language/runtime — recommend Rust + ratatui + crossterm.** Matches herdr
   itself, single static binary, excellent resize handling, and herdr already
   ships a Rust example plugin that builds with `cargo build --release` on
   install. Cost: users need a Rust toolchain at install time unless we also
   ship prebuilt binaries (see 02 § Distribution). Alternatives: Go + Bubble Tea
   (similar trade-offs), TypeScript + Ink (needs Node, weaker resize story).
2. **What is "the main agent"?** Recommend: the agent in the pane that was
   focused when the dashboard opened (from `HERDR_PLUGIN_CONTEXT_JSON`), with
   keys to switch to any other herdr agent. Alternative: a multi-root view that
   shows every herdr agent at once as equal peers.
3. **Default pane placement — recommend `split`** (sits beside the agent so you
   can watch both). Also expose actions for `tab` and `popup`.
4. **Agents outside herdr** — recommend herdr-only in plugin mode; a
   `--standalone` flag discovers recent sessions from disk (useful for dev and
   for people who run the binary directly).
5. **Plugin id / repo layout** — recommend id `m3-welch.agent-monitor`, manifest
   at the repo root, GitHub topic `herdr-plugin`.
6. **Prebuilt binaries** — recommend yes from v1.0 (GitHub Releases via CI) with
   cargo build as the fallback; can defer to after the MVP.

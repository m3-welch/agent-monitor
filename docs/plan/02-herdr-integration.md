# 02 — herdr integration

All facts here were checked against herdr's own docs and source at v0.9.5
(`docs/preview/website/src/content/docs/plugins.mdx`, `socket-api.mdx`,
`agents.mdx`, `src/api/schema/agents.rs`).

## Manifest (`herdr-plugin.toml`, repo root)

```toml
id = "m3-welch.agent-monitor"
name = "Agent Monitor"
version = "0.1.0"
min_herdr_version = "0.9.0"          # confirm the oldest version with every API we use
description = "Dashboard for agent and subagent activity (Claude Code, Copilot CLI)"
platforms = ["linux", "macos"]

[[build]]
command = ["sh", "scripts/install.sh"]  # download prebuilt binary, else cargo build --release

[[panes]]
id = "dashboard"
title = "Agent Monitor"
placement = "split"
command = ["./bin/agent-monitor"]

[[panes]]
id = "dashboard-popup"
title = "Agent Monitor"
placement = "popup"
width = "90%"
height = "85%"
command = ["./bin/agent-monitor", "--compact"]

[[actions]]
id = "open"
title = "Open agent monitor"
contexts = ["workspace"]
command = ["./bin/agent-monitor", "open", "--placement", "split"]
```

Notes:
- Pane entrypoints can be opened with
  `herdr plugin pane open --plugin m3-welch.agent-monitor --entrypoint dashboard`
  and `plugin.pane.open` can override placement (`overlay|popup|split|tab|zoomed`).
- Users bind a key in their herdr config:

  ```toml
  [[keys.command]]
  key = "prefix+m"
  type = "plugin_action"
  command = "m3-welch.agent-monitor.open"
  description = "agent monitor"
  ```

- Commands are argv arrays, not shell strings; the working directory is the
  plugin root.

## Distribution and install

```bash
herdr plugin install m3-welch/agent-monitor
```

- `scripts/install.sh` (the `[[build]]` step): detect OS/arch, try to download
  the matching binary from the GitHub Release for the manifest version and
  verify its SHA-256; if that fails or is unavailable, run
  `cargo build --release` and copy to `bin/`. Fails with a clear message if
  neither works (herdr shows build output on failure).
- Build steps get no herdr runtime env; that's fine for the build.
- Add GitHub topic `herdr-plugin` so the marketplace indexes it.
- Development: `cargo build && herdr plugin link .` (link does not run builds).
- README documents: install, keybinding snippet, recommended
  `herdr integration install claude` / `copilot` (gives exact session mapping),
  troubleshooting.

## Runtime environment used

| Variable | Use |
| --- | --- |
| `HERDR_SOCKET_PATH` | Primary transport (Unix socket, JSON lines) |
| `HERDR_BIN_PATH` | Fallback transport: `herdr api snapshot`, `herdr agent list --json` |
| `HERDR_PLUGIN_CONTEXT_JSON` | Which pane/agent was focused → initial "main agent" |
| `HERDR_PANE_ID` | Our own pane — excluded from the agent list |
| `HERDR_PLUGIN_STATE_DIR` | Persist UI prefs (hide-done toggle, last layout) |
| `HERDR_PLUGIN_CONFIG_DIR` | Optional `config.toml` (theme, paths overrides) |

## herdr API calls

| Call | Purpose |
| --- | --- |
| `session.snapshot` | Bootstrap: workspaces, tabs, panes, agents |
| `agent.list` / `agent.get` | Refresh agent records (`agent`, `agent_status`, `cwd`, `agent_session`, `name`, `terminal_title_stripped`) |
| `events.subscribe` | `pane.agent_detected`, `pane.agent_status_changed`, `pane.created`, `pane.closed`, `pane.exited`, `pane.updated` |
| `agent.focus` | "Jump to this agent" key (marks it seen in herdr too) |

Resync procedure (from herdr's docs): subscribe first, wait for
`subscription_started`, then `session.snapshot`; on `events_lost`, repeat.
Events are invalidation signals that trigger an authoritative re-read, not
payloads to replay.

## Optional later: Agents sidebar view

herdr's `agent.view.set` can filter its built-in Agents sidebar (e.g. hide
`done`). We could offer an action that mirrors our hide-done filter into the
sidebar, re-applied from a `[[startup]]` hook. Not needed for v1.

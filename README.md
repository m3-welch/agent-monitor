# agent-monitor

A [herdr](https://github.com/ogulcancelik/herdr) plugin: a terminal dashboard
for watching a coding agent and its subagents, for Claude Code and GitHub
Copilot CLI.

> **Status: early development (M4).** Works with Claude Code and Copilot CLI
> inside herdr 0.9.1 or newer, on Linux and macOS. Copilot support is built
> from Copilot's published event schema and hasn't been checked against a
> real recording yet. See [`docs/plan/`](docs/plan/README.md) for the plan
> and [`docs/formats/`](docs/formats/) for the harness log formats.

![Dashboard: the main agent on the left, subagent cards on the right](docs/screenshots/wide.png)

Press `Enter` on a subagent for its prompt, result and a timeline of what it did:

![Detail view for a subagent, beside the main agent](docs/screenshots/detail.png)

The layout adapts to the pane size: a card grid at medium widths, one line per
subagent when narrow.

<p>
  <img src="docs/screenshots/medium.png" alt="Medium width: main agent on top, a grid of subagent cards below" width="58%">
  <img src="docs/screenshots/narrow.png" alt="Narrow: main agent on top, one line per subagent" width="38%">
</p>

<sub>Screenshots are rendered from a made-up demo session by
<code>examples/screenshots.rs</code>.</sub>

## Install

```bash
herdr plugin install m3-welch/agent-monitor
```

The install step (`scripts/install.sh`) downloads a prebuilt binary for your
OS and CPU from the GitHub release that matches the plugin version, and checks
its SHA-256. Prebuilt binaries cover Linux (static, musl) and macOS, on
x86_64 and arm64. If there's no matching release, or the download or checksum
fails, it builds from source instead, which needs Rust (`cargo`, from
[rustup.rs](https://rustup.rs)). To always build from source, set
`AGENT_MONITOR_FROM_SOURCE=1` when installing.

### Open it

```bash
herdr plugin pane open --plugin m3-welch.agent-monitor --entrypoint dashboard        # split
herdr plugin pane open --plugin m3-welch.agent-monitor --entrypoint dashboard-popup  # popup
```

Or bind a key in herdr's `config.toml`:

```toml
[[keys.command]]
key = "prefix+a"
type = "plugin_action"
command = "m3-welch.agent-monitor.open"        # or .open-popup
description = "agent monitor"
```

The dashboard starts on the agent in the pane you were focused on.

### Exact session matching

herdr tells the dashboard which agent runs in which pane. To find that agent's
log, it uses the session id that herdr's integrations report. Without them it
falls back to the newest log for the pane's working directory and says so
("log matched by working directory (best guess)"). Install the integrations:

```bash
herdr integration install claude
herdr integration install copilot
```

## Develop

```bash
AGENT_MONITOR_FROM_SOURCE=1 sh scripts/install.sh   # build bin/agent-monitor
herdr plugin link .              # register this checkout with herdr
herdr plugin pane open --plugin m3-welch.agent-monitor --entrypoint dashboard

cargo test                       # unit, manifest and fixture tests
./bin/agent-monitor              # outside herdr it uses herdr's socket if found
./bin/agent-monitor --standalone # ignore herdr; show recently active sessions
./bin/agent-monitor --print-context

# Print the agent/subagent tree (uses herdr if its socket is found)
./bin/agent-monitor dump
./bin/agent-monitor dump --json
./bin/agent-monitor dump --watch                       # reprint on every change
./bin/agent-monitor dump --standalone --within-mins 30 # no herdr: scan recent sessions
```

To regenerate the screenshots (needs Node with Playwright and Chromium):

```bash
cargo run --example screenshots -- docs/screenshots
node scripts/screenshots.js docs/screenshots && rm docs/screenshots/*.html
```

## Keys

| Key | Action |
| --- | --- |
| `↑` `↓` / `j` `k` | Select subagent |
| `g` / `G` | First / last subagent |
| `Enter` | Details for the selected subagent (or the main agent, if focused) |
| `Tab` | Focus the main panel or the subagent list |
| `h` | Hide / show finished subagents (failed ones stay visible); remembered |
| `f` | Follow: keep the newest running subagent selected |
| `a` / `m` | Agents: every agent herdr knows about; `Enter` makes one the main agent |
| `[` / `]` | Previous / next main agent |
| `o` | Focus the agent's herdr pane |
| `?` | Help |
| `q` / `Esc` | Quit |

In the detail view:

| Key | Action |
| --- | --- |
| `↑` `↓` / `j` `k`, `PgUp` `PgDn` | Scroll the timeline |
| `g` / `G` | Oldest / newest (`G` resumes following new activity) |
| `p` / `r` | Expand / collapse the prompt / the result or error |
| `Esc` / `Backspace` | Back to the dashboard |

## Troubleshooting

**"Session log not found yet"**: no log was found for that pane's agent.
Logs are read from `~/.claude/projects` (or `$CLAUDE_CONFIG_DIR`) and
`~/.copilot/session-state` (or `$COPILOT_HOME`). A brand-new session may not
have written anything yet. Installing herdr's integrations (above) gives an
exact match.

**"log matched by working directory (best guess)"**: without herdr's
integration the newest session in that directory is used. With two agents in
the same directory it can pick the wrong one.

**"herdr unreachable"**: the dashboard couldn't reach herdr's socket
(`$HERDR_SOCKET_PATH`, else `~/.config/herdr/herdr.sock`). Outside herdr, use
`--standalone` to show recently active sessions instead.

**"Agent Monitor needs ≥40x8"**: the pane is too small; make it bigger or
use the popup.

**Install fails with "cargo not found"**: there's no prebuilt binary for this
version or platform. Install Rust, or install a released version.

**`o` from the popup hides the popup**: herdr hides a popup when focus moves
to another pane, and shows it again when you come back. Press `q` to close it.

**Nothing to debug with?** `agent-monitor dump` prints what the dashboard
sees (`--json` for everything, `--watch` to follow changes).

## Releasing

Bump `version` in both `herdr-plugin.toml` and `Cargo.toml` (a test checks
they match) and merge to `main`. Then either push a tag with the plain
version (e.g. `0.1.2`, no `v`), or on GitHub use **Releases → Draft a new
release**, type the version as a new tag on `main`, and publish. Either way
the release workflow builds the four binaries and attaches them, with
`.sha256` files and `SHA256SUMS`, to that version's release, which the install
step downloads.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.

# agent-monitor

A [herdr](https://github.com/ogulcancelik/herdr) plugin: a terminal dashboard
for watching a coding agent and its subagents, for Claude Code and GitHub
Copilot CLI.

> **Status: early development (M3).** The dashboard works: main agent
> panel, subagent list, live updates, a detail view for any agent,
> hide-done (`h`), and layouts from 200×60 down to 40×8. Packaging and
> prebuilt binaries come in M4. See [`docs/plan/`](docs/plan/README.md) for
> the plan and [`docs/formats/`](docs/formats/) for the harness log formats.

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

## Install (once released)

```bash
herdr plugin install m3-welch/agent-monitor
herdr plugin pane open --plugin m3-welch.agent-monitor --entrypoint dashboard
```

Installing builds from source, so it currently needs a Rust toolchain
(`cargo`). Prebuilt binaries are planned for M4.

For exact pane-to-session matching, also install herdr's integrations:

```bash
herdr integration install claude
herdr integration install copilot
```

## Develop

```bash
sh scripts/install.sh            # builds bin/agent-monitor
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
| `Tab` | Focus the main panel or the subagent list |
| `Enter` | Details for the selected subagent (or the main agent, if focused) |
| `h` | Hide / show finished subagents (failed ones stay visible); remembered |
| `[` / `]` | Previous / next main agent |
| `q` / `Esc` | Quit |

In the detail view:

| Key | Action |
| --- | --- |
| `↑` `↓` / `j` `k`, `PgUp` `PgDn` | Scroll the timeline |
| `g` / `G` | Oldest / newest (`G` resumes following new activity) |
| `p` / `r` | Expand / collapse the prompt / the result or error |
| `Esc` / `Backspace` | Back to the dashboard |
| `q` | Quit |

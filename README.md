# agent-monitor

A [herdr](https://github.com/ogulcancelik/herdr) plugin: a terminal dashboard
for watching a coding agent and its subagents, for Claude Code and GitHub
Copilot CLI.

> **Status: early development (M2).** The dashboard works: main agent
> panel, subagent list, live updates, hide-done (`h`), resizing. Detail view
> and remaining layout tiers come in M3. See [`docs/plan/`](docs/plan/README.md). See [`docs/plan/`](docs/plan/README.md) for the plan and
> [`docs/formats/`](docs/formats/) for the harness log formats.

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

## Keys

| Key | Action |
| --- | --- |
| `↑` `↓` / `j` `k` | Select subagent |
| `g` / `G` | First / last subagent |
| `h` | Hide / show finished subagents (failed ones stay visible); remembered |
| `[` / `]` | Previous / next main agent |
| `q` / `Esc` | Quit |

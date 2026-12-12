# agent-monitor

A [herdr](https://github.com/ogulcancelik/herdr) plugin: a terminal dashboard
for watching a coding agent and its subagents, for Claude Code and GitHub
Copilot CLI.

> **Status: early development (M0).** The plugin pane currently shows a
> placeholder screen. See [`docs/plan/`](docs/plan/README.md) for the plan and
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
./bin/agent-monitor              # runs standalone outside herdr too
./bin/agent-monitor --print-context
```

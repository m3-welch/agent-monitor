#!/bin/sh
# Build step for `herdr plugin install` (and for local dev before `herdr plugin link`).
# M0: builds from source with cargo. M4 adds a prebuilt-binary download first.
set -eu
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null 2>&1; then
  echo "agent-monitor: cargo not found. Install Rust from https://rustup.rs and retry." >&2
  exit 1
fi

cargo build --release --locked
mkdir -p bin
cp target/release/agent-monitor bin/agent-monitor
echo "agent-monitor: built bin/agent-monitor"

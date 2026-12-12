#!/bin/sh
# Build step for `herdr plugin install` (and for local dev before `herdr plugin link`).
#
# 1. Download the prebuilt binary for this OS/CPU from the GitHub release that
#    matches the manifest version, and check its SHA-256.
# 2. If that isn't possible (no release yet, offline, unknown platform, bad
#    checksum), build from source with cargo.
#
# Environment:
#   AGENT_MONITOR_FROM_SOURCE=1   skip the download and always build with cargo
#   AGENT_MONITOR_RELEASE_URL     base URL for release assets (testing/mirrors);
#                                 default https://github.com/m3-welch/agent-monitor/releases/download
set -eu
cd "$(dirname "$0")/.."

say() { echo "agent-monitor: $*" >&2; }

version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' herdr-plugin.toml | head -n 1)

target() {
  os=$(uname -s)
  arch=$(uname -m)
  case "$arch" in
    x86_64 | amd64) arch=x86_64 ;;
    arm64 | aarch64) arch=aarch64 ;;
    *) return 1 ;;
  esac
  case "$os" in
    Linux) echo "$arch-unknown-linux-musl" ;;
    Darwin) echo "$arch-apple-darwin" ;;
    *) return 1 ;;
  esac
}

fetch() { # url dest
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 2 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    return 1
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  else
    return 1
  fi
}

download() {
  [ -n "$version" ] || { say "no version in herdr-plugin.toml"; return 1; }
  t=$(target) || { say "no prebuilt binary for $(uname -s) $(uname -m)"; return 1; }
  base=${AGENT_MONITOR_RELEASE_URL:-https://github.com/m3-welch/agent-monitor/releases/download}
  name="agent-monitor-v$version-$t.tar.gz"
  url="$base/v$version/$name"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT

  say "downloading $url"
  fetch "$url" "$tmp/$name" || { say "download failed"; return 1; }
  fetch "$url.sha256" "$tmp/$name.sha256" || { say "checksum download failed"; return 1; }
  want=$(cut -d ' ' -f 1 <"$tmp/$name.sha256")
  got=$(sha256 "$tmp/$name") || { say "no sha256sum or shasum to verify with"; return 1; }
  if [ "$want" != "$got" ]; then
    say "checksum mismatch (expected $want, got $got)"
    return 1
  fi
  # `set -e` doesn't apply inside `if ! (download)`, so check each step.
  tar -xzf "$tmp/$name" -C "$tmp" || { say "couldn't unpack $name"; return 1; }
  "$tmp/agent-monitor" --version >/dev/null 2>&1 || { say "downloaded binary doesn't run"; return 1; }
  mkdir -p bin && cp "$tmp/agent-monitor" bin/agent-monitor && chmod +x bin/agent-monitor || return 1
  say "installed prebuilt v$version for $t (sha256 verified)"
}

build() {
  if ! command -v cargo >/dev/null 2>&1; then
    say "cargo not found. Install Rust from https://rustup.rs and retry,"
    say "or wait for a release that has a prebuilt binary for your platform."
    exit 1
  fi
  cargo build --release --locked
  mkdir -p bin
  cp target/release/agent-monitor bin/agent-monitor
  say "built bin/agent-monitor from source"
}

if [ "${AGENT_MONITOR_FROM_SOURCE:-}" = 1 ]; then
  build
elif ! (download); then
  say "falling back to building from source"
  build
fi

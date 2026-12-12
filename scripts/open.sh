#!/bin/sh
# Plugin action: open a dashboard pane. Bind it to a key in herdr's config:
#   [[keys.command]]
#   key = "prefix+a"
#   type = "plugin_action"
#   command = "m3-welch.agent-monitor.open"
set -eu
exec "${HERDR_BIN_PATH:-herdr}" plugin pane open \
  --plugin "${HERDR_PLUGIN_ID:-m3-welch.agent-monitor}" --entrypoint "${1:-dashboard}"

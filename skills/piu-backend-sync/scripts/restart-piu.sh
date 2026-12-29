#!/bin/bash
# Local macOS verification only. Do not launch over a process still quitting.
set -eu

wait_for_exit() {
  local deadline=$((SECONDS + 30))
  while true; do
    if pgrep -x Piu >/dev/null; then
      (( SECONDS < deadline )) || return 1
      sleep 1
    else
      # pgrep reports 1 for no matches and higher statuses for errors.
      [[ $? == 1 ]]
      return
    fi
  done
}

wait_for_mcp() {
  local deadline=$((SECONDS + 30)) reply
  while (( SECONDS < deadline )); do
    if reply=$(curl -q -fs --noproxy '*' --max-time 2 http://127.0.0.1:3333/mcp \
      -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
      -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"piu-restart","version":"1"}}}') &&
      [[ $reply == *'"serverInfo"'* && $reply == *'"protocolVersion"'* ]]; then
      return 0
    fi
    sleep 1
  done
  return 1
}

osascript -e 'if application "Piu" is running then tell application "Piu" to quit'
wait_for_exit || { echo 'Cannot confirm Piu exited. Stopping.' >&2; exit 1; }

for attempt in 1 2; do
  if open -a Piu && wait_for_mcp; then
    exit 0
  fi
  if (( attempt == 1 )); then sleep 2; fi
done

echo 'Piu launch or MCP readiness failed twice. Leave the checkpoint unchanged.' >&2
exit 1

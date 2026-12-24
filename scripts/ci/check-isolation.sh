#!/usr/bin/env bash
# A build from a checkout must never touch an installed VoiceFlow: its data, its v1 import source, its autostart entry
# or its desktop file. Starts the real tray app on a virtual display in a throwaway HOME that looks like a user's, turns
# "launch at login" on, quits, and compares. For a disposable machine only.
#   scripts/ci/check-isolation.sh BINARY      (built with --features e2e, so it can be driven)
set -euo pipefail
[ "${CI:-}" = true ] || { echo "check-isolation: only on a CI runner" >&2; exit 2; }
bin=$(realpath "${1:?usage: check-isolation.sh BINARY}")
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
export HOME=$home XDG_DATA_HOME=$home/.local/share XDG_CONFIG_HOME=$home/.config XDG_CACHE_HOME=$home/.cache
export XDG_RUNTIME_DIR=$home/run
unset VOICEFLOW_DATA_DIR VOICEFLOW_V1_DB
mkdir -p "$XDG_DATA_HOME/VoiceFlow" "$XDG_DATA_HOME/applications" "$XDG_CONFIG_HOME/autostart" "$home/.VoiceFlow"
mkdir -m 700 "$XDG_RUNTIME_DIR"
echo installed >"$XDG_DATA_HOME/VoiceFlow/voiceflow.db"
echo v1 >"$home/.VoiceFlow/VoiceFlow.db"
snapshot() {
  find "$XDG_DATA_HOME/VoiceFlow" "$XDG_DATA_HOME/applications" "$XDG_CONFIG_HOME/autostart" "$home/.VoiceFlow" \
    -type f -exec sha256sum {} + | sort -k2
}
before=$(snapshot)

# The same path a user's click takes: the app itself writes the autostart entry.
xvfb-run -a dbus-run-session -- bash -c '
  "$1" >"$HOME/app.log" 2>&1 & app=$!
  data=$XDG_DATA_HOME/VoiceFlow-dev
  for _ in $(seq 100); do [ -S "$data/e2e/control.sock" ] && break; sleep 0.2; done
  export VOICEFLOW_DATA_DIR=$data
  s=$("$1" e2e call get_settings | python3 -I -c "
import json, sys
s = json.load(sys.stdin)[\"ok\"]; s[\"general\"][\"launch_at_login\"] = True
print(json.dumps({\"settings\": s}))") && "$1" e2e call set_settings "$s" >/dev/null
  "$1" e2e call quit >/dev/null || kill "$app"
  wait "$app" || true
' _ "$bin" || true
tail -5 "$home/app.log"

after=$(snapshot)
if [ "$before" = "$after" ] && [ -d "$XDG_DATA_HOME/VoiceFlow-dev" ]; then
  echo "PASS a checkout build kept to its own VoiceFlow-dev profile"
else
  echo "FAIL a checkout build changed the installed profile:"
  diff <(echo "$before") <(echo "$after") || true
  [ -d "$XDG_DATA_HOME/VoiceFlow-dev" ] || echo "     and never created VoiceFlow-dev"
  exit 1
fi

#!/usr/bin/env bash
# Incremental cost of a leaf edit, a vf-core edit (every crate rechecks: the ceiling for one merged crate) and an app edit.
cd /data/voiceflow-v2/wt/q-architecture
t() { local s=$(date +%s%N); "$@" >/dev/null 2>&1; local c=$?; echo "$(( ($(date +%s%N)-s)/1000000 )) ms exit=$c"; }
cargo test -p vf-input --test probe_hold_down -- --nocapture 2>/dev/null | grep PROBE > /data/voiceflow-v2/redo/answers/architecture/hold-down-probe.txt
echo "first check: $(t cargo check -p voiceflow)"
for r in 1 2 3; do
  echo "no change: $(t cargo check -p voiceflow)"
  touch crates/vf-text/src/lib.rs; echo "vf-text + app: $(t cargo check -p voiceflow)"
  touch crates/vf-core/src/lib.rs; echo "vf-core, all crates: $(t cargo check -p voiceflow)"
  touch app/src-tauri/src/lib.rs; echo "app only: $(t cargo check -p voiceflow)"
done

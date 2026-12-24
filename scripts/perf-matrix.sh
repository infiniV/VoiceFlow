#!/usr/bin/env bash
# U3.e2e matrix: run scripts/e2e-linux.sh N times against a prebuilt binary and log /proc/loadavg around each run.
# Usage: perf-matrix.sh <label> <runs> [steps]
# Env: CARGO_TARGET_DIR (binary under release-fast/), VF_E2E_COMPUTE (cpu|gpu), OUT (default evidence/e2e).
# Writes $OUT/<label>/runs.tsv (run, rc, load before/after, summary path) and copies each summary.txt beside it.
set -uo pipefail
LABEL=$1 RUNS=$2 STEPS=${3:-"1 2 3 4"}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${OUT:-/data/voiceflow-v2/evidence/e2e}/$LABEL
mkdir -p "$OUT/results"
TSV=$OUT/runs.tsv
[ -f "$TSV" ] || printf 'run\trc\tload_before\tload_after\tsummary\n' >"$TSV"
start=$(($(tail -n +2 "$TSV" | wc -l) + 1))
for i in $(seq "$start" $((start + RUNS - 1))); do
  lb=$(cut -d' ' -f1-3 /proc/loadavg)
  VF_E2E_PROFILE=release-fast VF_E2E_SKIP_BUILD=1 VF_E2E_STEPS="$STEPS" VF_E2E_RESULTS="$OUT/results" \
    bash "$ROOT/scripts/e2e-linux.sh" >"$OUT/run-$i.out" 2>&1
  rc=$?
  la=$(cut -d' ' -f1-3 /proc/loadavg)
  s=$(grep -o 'results: .*' "$OUT/run-$i.out" | tail -1 | cut -d' ' -f2)
  [ -n "$s" ] && cp "$s" "$OUT/summary-$i.txt"
  printf '%s\t%s\t%s\t%s\t%s\n' "$i" "$rc" "$lb" "$la" "$s" >>"$TSV"
  echo "$LABEL run $i rc=$rc load $lb -> $la"
  sleep 2
done

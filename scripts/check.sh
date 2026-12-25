#!/usr/bin/env bash
# The gate. Full mode is what CI runs on Linux, macOS and Windows; `--fast` is the agent inner loop.
#   scripts/check.sh          fmt, repo rules, docs, cue sounds (Linux), clippy, all tests, e2e feature (Linux), bindings drift,
#                             the pill in a headless browser (Linux), frontend build
#   scripts/check.sh --fast   fmt, repo rules, docs, cue sounds (Linux), clippy, tests of changed crates, bindings drift if
#                             Rust changed, frontend typecheck + lint + test, the pill (Linux)
#   scripts/check.sh LANE     one third of the full mode, for CI, which runs the three beside each other:
#                               text     what needs no Rust build: fmt, repo rules, docs, cue sounds, the frontend, the pill
#                               clippy   clippy, also with the e2e feature
#                               test     all tests, also with the e2e feature, and bindings drift
# The Rust and frontend lanes run in parallel; each prints its steps with timings when it finishes.
set -euo pipefail
cd "$(dirname "$0")/.."

FAST=0
LANES="text clippy test"
case "${1:-}" in
  --fast) FAST=1 ;;
  text | clippy | test) LANES=$1 ;;
  "") ;;
  *) echo "usage: scripts/check.sh [--fast | text | clippy | test]" >&2; exit 2 ;;
esac
has() { [[ " $LANES " == *" $1 "* ]]; }

# Milliseconds; EPOCHREALTIME needs bash 5, macOS' /bin/bash 3.2 falls back to whole seconds.
now() { if [ -n "${EPOCHREALTIME:-}" ]; then t=${EPOCHREALTIME/[.,]/}; echo "${t:0:13}"; else echo "$(($(date +%s) * 1000))"; fi; }
step() {
  local name=$1 t0 rc=0
  shift
  printf '\n== %s\n' "$name"
  t0=$(now)
  "$@" || rc=$?
  printf -- '-- %s: %ss%s\n' "$name" "$(awk -v a="$t0" -v b="$(now)" 'BEGIN{printf "%.1f", (b-a)/1000}')" \
    "$([ $rc = 0 ] || echo " FAILED (exit $rc)")"
  return $rc
}

# Packages whose files changed against $CHECK_BASE (default: the merge base with origin/v2, else HEAD), plus uncommitted and untracked files.
# Prints "ALL" when a workspace-wide file changed.
changed_packages() {
  local base
  base=${CHECK_BASE:-$(git merge-base HEAD origin/v2 2>/dev/null || git rev-parse HEAD)}
  { git diff --name-only "$base"; git ls-files -o --exclude-standard; } | sort -u | awk '
    /^(Cargo\.toml|Cargo\.lock|clippy\.toml|rustfmt\.toml)$/ { all = 1 }
    /^crates\/[^\/]+\// { split($0, p, "/"); pk[p[2]] = 1 }
    /^app\/src-tauri\// { pk["voiceflow"] = 1 }
    END { if (all) print "ALL"; else for (k in pk) print k }'
}

bindings_drift() { git diff --exit-code -- app/src/lib/bindings.ts; }

text_steps() {
  step "cargo fmt" cargo fmt --all --check
  step "repo rules" node scripts/lint-repo.mjs
  step "docs" node scripts/lint-docs.mjs
  # Needs numpy. The files are the same on every system, so one of them is enough.
  if [ "$(uname -s)" = Linux ]; then step "cue sounds" python3 scripts/gen-cues.py --check; fi
}

# The agent test mode (scripts/vf-agent, scripts/agent-e2e.sh) lives behind `e2e`; lint and test it so it can't rot.
clippy_steps() {
  step "cargo clippy" cargo clippy --workspace --all-targets -- -D warnings
  if [ $FAST = 0 ] && [ "$(uname -s)" = Linux ]; then
    # Cargo picks library features per set of selected packages: `-p voiceflow` alone compiles tauri and about 80 other
    # crates again. `--workspace` reuses what the step above built.
    step "e2e clippy" cargo clippy --workspace --features voiceflow/e2e --all-targets -- -D warnings
  fi
}

test_steps() {
  if [ $FAST = 1 ]; then
    local pkgs
    pkgs=$(changed_packages)
    if [ "$pkgs" = ALL ]; then
      step "cargo test (workspace)" cargo test --workspace
    elif [ -n "$pkgs" ]; then
      # shellcheck disable=SC2046
      step "cargo test ($(echo $pkgs))" cargo test $(printf -- '-p %s ' $pkgs)
      # Any Rust change can reshape a command or type the frontend sees.
      step "bindings export" cargo test -p voiceflow --lib export_bindings
    else
      printf '\n== cargo test: no Rust changes, skipped\n'
    fi
  else
    step "cargo test" cargo test --workspace # includes export_bindings
    if [ "$(uname -s)" = Linux ]; then
      # Re-runs export_bindings with e2e on, so the feature can't add commands to bindings.ts unnoticed.
      # voiceflow and vf-output change with e2e, and one time limit in vf-stt, whose tests are the same without it; vf-llm and
      # vf-platform are here so the libraries are reused, as above.
      step "e2e test" cargo test -p voiceflow -p vf-output -p vf-llm -p vf-platform --features voiceflow/e2e
    fi
  fi
  step "bindings drift" bindings_drift
}

rust_lane() {
  if has text; then text_steps; fi
  if has clippy; then clippy_steps; fi
  if has test; then test_steps; fi
}

# The frontend tools don't share state, so they run side by side; outputs print in a fixed order.
frontend_lane() {
  local rc=0
  ( step "typecheck" pnpm -C app typecheck ) >"$logs/fe-tsc" 2>&1 &
  local tsc=$!
  ( step "eslint" pnpm -C app lint ) >"$logs/fe-eslint" 2>&1 &
  local eslint=$!
  ( step "vitest" pnpm -C app test ) >"$logs/fe-vitest" 2>&1 &
  local vitest=$!
  # Needs a Chromium (VF_CHROMIUM, Playwright's, or one on PATH) and fails without it.
  local pill=
  if [ "$(uname -s)" = Linux ]; then ( step "pill check" node scripts/pill-check.mjs ) >"$logs/fe-pill" 2>&1 & pill=$!; fi
  if [ $FAST = 0 ]; then ( step "vite build" pnpm -C app build ) >"$logs/fe-build" 2>&1 || rc=1; fi
  wait $tsc || rc=1
  wait $eslint || rc=1
  wait $vitest || rc=1
  [ -z "$pill" ] || wait $pill || rc=1
  cat "$logs"/fe-tsc "$logs"/fe-eslint "$logs"/fe-vitest
  [ -z "$pill" ] || cat "$logs/fe-pill"
  [ $FAST = 1 ] || cat "$logs/fe-build"
  return $rc
}

! has text || [ -d app/node_modules ] || pnpm -C app install --frozen-lockfile

logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
t0=$(now)
( set -e; rust_lane ) >"$logs/rust" 2>&1 &
rust_pid=$!
( set -e; ! has text || frontend_lane ) >"$logs/frontend" 2>&1 &
fe_pid=$!
rust_rc=0 fe_rc=0
wait $fe_pid || fe_rc=$?
printf '\n######## frontend lane\n'; cat "$logs/frontend"
wait $rust_pid || rust_rc=$?
printf '\n######## rust lane\n'; cat "$logs/rust"

total=$(awk -v a="$t0" -v b="$(now)" 'BEGIN{printf "%.1f", (b-a)/1000}')
printf '\n== summary (%ss, %s)\n' "$total" "$([ $FAST = 1 ] && echo fast || echo "$LANES")"
grep -h '^-- ' "$logs/rust" "$logs/frontend" || true
# Libraries the e2e steps had to compile again: the package lists there no longer match `--workspace`.
again=$(awk '/^== e2e /{on=1} on && /^ *(Compiling|Checking) / && !/\(/{n++} END{print n+0}' "$logs/rust")
[ "$again" = 0 ] || printf 'note: the e2e steps compiled %s downloaded crates again; see the e2e steps in scripts/check.sh\n' "$again"
if [ $rust_rc != 0 ] || [ $fe_rc != 0 ]; then
  printf '\ncheck.sh: FAILED (rust lane exit %s, frontend lane exit %s)\n' $rust_rc $fe_rc
  exit 1
fi
printf '\ncheck.sh: all gates passed\n'

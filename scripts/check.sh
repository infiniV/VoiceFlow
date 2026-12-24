#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$*"; }

step cargo fmt
cargo fmt --all --check
step cargo clippy
cargo clippy --workspace --all-targets -- -D warnings
step cargo test
cargo test --workspace
step bindings drift
cargo test -p voiceflow export_bindings
git diff --exit-code -- app/src/lib/bindings.ts
if [ "$(uname -s)" = Linux ]; then
  # The agent test mode (scripts/vf-agent, scripts/agent-e2e.sh) lives behind `e2e`; lint and test it so it can't rot.
  step "e2e feature (agent test mode)"
  cargo clippy -p voiceflow --features e2e --all-targets -- -D warnings
  cargo test -p voiceflow -p vf-output --features voiceflow/e2e
fi
step frontend
[ -d app/node_modules ] || pnpm -C app install --frozen-lockfile
pnpm -C app typecheck
pnpm -C app lint
pnpm -C app test
pnpm -C app build
printf '\ncheck.sh: all gates passed\n'

#!/usr/bin/env bash
# Every gate CI runs. Exits non-zero on the first failure.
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
step frontend
[ -d app/node_modules ] || pnpm -C app install --frozen-lockfile
pnpm -C app typecheck
pnpm -C app lint
pnpm -C app test
pnpm -C app build
printf '\ncheck.sh: all gates passed\n'

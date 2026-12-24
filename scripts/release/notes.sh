#!/usr/bin/env bash
# Prints the CHANGELOG.md section for one version (heading `## X.Y.Z`, optionally followed by a date).
set -euo pipefail
cd "$(dirname "$0")/../.."
v=${1:?usage: notes.sh X.Y.Z}
body=$(awk -v v="$v" '/^## / { on = ($2 == v) ; next } on' CHANGELOG.md)
[ -n "${body//[[:space:]]/}" ] || { echo "notes: CHANGELOG.md has no text under '## $v'" >&2; exit 1; }
printf '%s\n' "$body"

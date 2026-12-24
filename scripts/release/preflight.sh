#!/usr/bin/env bash
# Fails unless every version string agrees, the tag matches it and CHANGELOG.md has a section for it.
#   scripts/release/preflight.sh [vX.Y.Z]     prints version= and prerelease= lines for $GITHUB_OUTPUT
set -euo pipefail
cd "$(dirname "$0")/../.."
json() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$1"; }
cargo=$(python3 -I -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
tauri=$(json app/src-tauri/tauri.conf.json)
npm=$(json app/package.json)
if [ "$cargo" != "$tauri" ] || [ "$cargo" != "$npm" ]; then
  echo "preflight: versions differ: Cargo.toml $cargo, tauri.conf.json $tauri, app/package.json $npm" >&2
  exit 1
fi
tag=${1:-}
if [ -n "$tag" ]; then
  [ "$tag" = "v$cargo" ] || { echo "preflight: tag $tag but the code says $cargo" >&2; exit 1; }
  scripts/release/notes.sh "$cargo" >/dev/null
fi
echo "version=$cargo"
case $cargo in *-*) echo "prerelease=true" ;; *) echo "prerelease=false" ;; esac

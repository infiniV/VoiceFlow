#!/usr/bin/env bash
# Puts the pinned headless Chromium for scripts/pill-check.mjs into DIR and prints the path to give VF_CHROMIUM.
#   scripts/ci/fetch-chromium.sh DIR
# The same build the pill was checked with on the build server; a runner's own Chrome changes under us.
set -euo pipefail
dir=${1:?usage: fetch-chromium.sh DIR}
VERSION=161.0.8219.4
SHA=5a72bbd73f9031eaca95a604d8e0c2a88286bf35109f2036928ca28c0152a430
mkdir -p "$dir"
zip=$dir/chrome-headless-shell-$VERSION.zip
if ! echo "$SHA  $zip" | sha256sum -c --quiet - >/dev/null 2>&1; then
  curl -fsSL --retry 5 --retry-all-errors -o "$zip" \
    "https://storage.googleapis.com/chrome-for-testing-public/$VERSION/linux64/chrome-headless-shell-linux64.zip"
  echo "$SHA  $zip" | sha256sum -c --quiet - >&2
fi
python3 -I -m zipfile -e "$zip" "$dir"
bin=$(realpath "$dir")/chrome-headless-shell-linux64/chrome-headless-shell
chmod +x "$bin"
"$bin" --version >&2
echo "$bin"

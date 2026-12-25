#!/usr/bin/env bash
# Puts the end-to-end test's speech model, VAD model and clip (340 MB) into DIR, by default where scripts/vf-agent looks
# for them. URLs and hashes come from the app's own catalog.
set -euo pipefail
dir=${1:-$HOME/.cache/voiceflow-test-models}
cd "$(dirname "$0")/../.."
mkdir -p "$dir"
fetch() { # fetch FILE URL SHA256
  local f=$dir/$1
  if ! echo "$3  $f" | sha256sum -c --quiet - 2>/dev/null; then
    curl -fsSL --retry 5 --retry-all-errors -o "$f" "$2"
    echo "$3  $f" | sha256sum -c -
  fi
}
while IFS=$'\t' read -r file url sha; do fetch "$file" "$url" "$sha"; done < <(python3 -I - <<'P'
import json
catalog = json.load(open("crates/vf-stt/catalog.json"))
models = catalog if isinstance(catalog, list) else catalog["models"]
for m in models:
    if m["id"] in ("cohere-2-nano-q4", "silero-vad"):
        print(m["file"], m["url"], m["sha256"], sep="\t")
P
)
fetch jfk.wav https://raw.githubusercontent.com/ggml-org/whisper.cpp/c331e9ca30b539cb5104150cabd654b6d6cd011c/samples/jfk.wav \
  59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e
ls -l "$dir"

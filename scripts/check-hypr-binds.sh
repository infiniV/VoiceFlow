#!/usr/bin/env bash
# Laptop check: does the bind snippet we generate report every key release in a real Hyprland? Runs a headless Hyprland
# in a sandbox (no window, input device or host Wayland socket) and presses the keys on a virtual keyboard inside it.
#   scripts/check-hypr-binds.sh            the generated snippet (vf-input's golden file)
#   scripts/check-hypr-binds.sh --protocol no binds at all: the hotkey protocol alone (0.56; 0.57 only taps Ctrl+Super)
#   scripts/check-hypr-binds.sh --judge F  judge a saved transcript, no Hyprland needed
# Needs hyprland 0.56+, bwrap, gcc, g++, wayland-client and xkbcommon headers. Exits 0 only if both orders of
# Ctrl+Super report a press and then a release.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
REPRO=$ROOT/docs/v2/redo/evidence/dictation-loop/hypr-repro

judge() {
  python3 -I - "$1" <<'PY'
import re, sys
takes, name = {}, None
for line in open(sys.argv[1]):
    if re.match(r" \S.*", line):
        name = line.strip(); takes[name] = []
    elif name and "->" in line:
        takes[name] += [w.upper() for w in re.findall(r"PRESSED|RELEASED|(?<=hk-)(?:pressed|released)", line.split("->")[1])]
bad = 0
for want in ("Ctrl+Super, Super released first", "Ctrl+Super, Ctrl released first", "Super then Ctrl"):
    got = takes.get(want, [])
    ok = "PRESSED" in got and "RELEASED" in got[got.index("PRESSED"):]
    bad += not ok
    print("PASS" if ok else "FAIL", want, "::", " ".join(got) or "nothing reported")
sys.exit(bad > 0)
PY
}
[ "${1:-}" = --judge ] && { judge "$2"; exit; }

T=$(mktemp -d "${XDG_CACHE_HOME:-$HOME/.cache}/vf-hypr-binds.XXXXXX")
trap 'rm -rf "$T"' EXIT
cp "$REPRO"/run.sh "$REPRO"/*.c "$REPRO"/*.h "$REPRO"/shim.cpp "$T"
# shellcheck disable=SC2046
gcc -o "$T/client" "$T"/{client,gs,vk,vh}.c $(pkg-config --cflags --libs wayland-client xkbcommon)
g++ -shared -fPIC -o "$T/shim.so" "$T/shim.cpp"
{
  echo 'hl.config({ misc = { disable_hyprland_logo = true, disable_splash_rendering = true }, animations = { enabled = false } })'
  [ "${1:-}" = --protocol ] || grep '^hl\.bind' "$ROOT/crates/vf-input/tests/golden/hyprland-global.txt" | grep ':hold"'
} >"$T/snippet.lua"
[ "${1:-}" = --protocol ] && export VF_HOTKEY=1
"$T/run.sh" "$T/snippet.lua" | tee "$T/transcript.txt"
judge "$T/transcript.txt"

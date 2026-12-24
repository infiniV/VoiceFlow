#!/usr/bin/env bash
# Hotkey and paste against a real macOS desktop. For a disposable machine: it types into TextEdit and takes screenshots.
# GitHub's macOS runners grant Accessibility and event posting to /bin/bash (runner-images, configure-tccdb-macos.sh).
set -euo pipefail
[ "${CI:-}" = true ] || { echo "live-macos: only on a CI runner" >&2; exit 2; }
out=${1:-live-out}
mkdir -p "$out"
sw_vers | tee "$out/os.txt"
cargo build -p vf-input --example listen -p vf-output --example deliver
bin=${CARGO_TARGET_DIR:-target}/debug/examples
bad=0

"$bin/listen" mac 8 >"$out/listen.txt" 2>&1 &
listener=$!
sleep 3
osascript -e 'tell application "System Events"' -e 'key down control' -e 'key down command' -e 'delay 0.6' \
  -e 'key up command' -e 'key up control' -e 'end tell' || true
wait "$listener" || true
cat "$out/listen.txt"
if grep -q 'Pressed(Hold)' "$out/listen.txt" && grep -q 'Released(Hold)' "$out/listen.txt"; then
  echo "PASS hold hotkey: press and release"
else
  echo "FAIL hold hotkey"; bad=1
fi

text='VoiceFlow héllo wörld 東京'
osascript -e 'tell application "TextEdit"' -e 'activate' -e 'make new document' -e 'end tell'
sleep 2
"$bin/deliver" "$text" >"$out/deliver.txt" 2>&1 || true
cat "$out/deliver.txt"
screencapture -x "$out/textedit.png" || true
got=$(osascript -e 'tell application "TextEdit" to get text of front document')
if [ "$got" = "$text" ]; then echo "PASS paste into TextEdit"; else echo "FAIL paste into TextEdit: got '$got'"; bad=1; fi
grep -q 'com.apple.TextEdit' "$out/deliver.txt" && echo "PASS focused app" || { echo "FAIL focused app"; bad=1; }
exit $bad

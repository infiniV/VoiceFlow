#!/usr/bin/env bash
# Hotkey, paste and the pill against a real macOS desktop. For a disposable machine: it types into TextEdit and takes screenshots.
# GitHub's macOS runners grant Accessibility and event posting to /bin/bash (runner-images, configure-tccdb-macos.sh).
set -euo pipefail
[ "${CI:-}" = true ] || { echo "live-macos: only on a CI runner" >&2; exit 2; }
out=${1:-live-out}
mkdir -p "$out"
sw_vers | tee "$out/os.txt"
cargo build -p vf-input --example listen -p vf-output --example deliver
bin=${CARGO_TARGET_DIR:-target}/debug/examples
bad=0

xcrun swiftc -o "$bin/hold-keys" scripts/ci/hold-keys.swift
screencapture -x "$out/before.png" || true
"$bin/listen" mac 8 >"$out/listen.txt" 2>&1 &
listener=$!
sleep 3
"$bin/hold-keys" | tee "$out/keys.txt" || true
wait "$listener" || true
cat "$out/listen.txt"
if grep -q 'Down(Hold)' "$out/listen.txt" && grep -q 'Up { action: Hold' "$out/listen.txt"; then
  echo "PASS hold hotkey: press and release"
else
  echo "FAIL hold hotkey"; bad=1
fi

text='VoiceFlow héllo wörld 東京'
# An empty file of its own: without one TextEdit may start with a file dialog, and then it answers no script.
: >"$out/note.txt"
open -a TextEdit "$out/note.txt"
sleep 5
"$bin/deliver" "$text" >"$out/deliver.txt" 2>&1 || true
cat "$out/deliver.txt"
screencapture -x "$out/textedit.png" || true
# Saved and read from the file: the runner may not send TextEdit a script.
"$bin/hold-keys" save >>"$out/keys.txt" || true
sleep 3
got=$(cat "$out/note.txt")
if [ "$got" = "$text" ]; then echo "PASS paste into TextEdit"; else echo "FAIL paste into TextEdit: got '$got'"; bad=1; fi
grep -q 'com.apple.TextEdit' "$out/deliver.txt" && echo "PASS focused app" || { echo "FAIL focused app"; bad=1; }

# The app itself, from its bundle. A file plays instead of the microphone, and no speech model is there: the pill shows
# that VoiceFlow listens all the same. Started from here it has this shell's permissions, not its own.
pnpm -C app exec tauri build --debug --bundles app --features e2e
app=$PWD/${CARGO_TARGET_DIR:-target}/debug/bundle/macos/VoiceFlow.app
vf=$app/Contents/MacOS/voiceflow
plutil -extract LSUIElement raw "$app/Contents/Info.plist" | grep -qx true && echo "PASS no Dock icon in the plist" || { echo "FAIL LSUIElement"; bad=1; }
VOICEFLOW_DATA_DIR=$(mktemp -d)
export VOICEFLOW_DATA_DIR
python3 scripts/ci/pill_picture.py wav "$out/tone.wav"
"$vf" doctor >"$out/doctor.json"
grep -q '"MacEventTap"' "$out/doctor.json" && echo "PASS doctor" || { echo "FAIL doctor"; bad=1; }
front() { osascript -e 'tell application "System Events" to get name of first process whose frontmost is true'; }
"$vf" ptt cancel >"$out/app.txt" 2>&1 & # a first start with a command opens no window
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
log=$VOICEFLOW_DATA_DIR/logs/voiceflow.log
placed() { sed -n 's/.*pill placed at \(-*[0-9.]*\),\(-*[0-9.]*\).*/\1 \2/p' "$log" | tail -1; }
for _ in $(seq 60); do [ -n "$(placed 2>/dev/null)" ] && break; sleep 1; done
sleep 5
front_before=$(front || true)
read -r x y <<<"$(placed)" || true
# In points, as the pill's place is.
shot() { screencapture -x -R "${x%.*},${y%.*},400,104" "$out/$1.png" && sips -s format bmp "$out/$1.png" --out "$out/$1.bmp" >/dev/null; }
if [ -n "${x:-}" ]; then
  shot pill-before || true
  "$vf" ptt start --audio-file "$PWD/$out/tone.wav" || true
  sleep 3
  shot pill-after || true
  screencapture -x "$out/pill-screen.png" || true
  front_during=$(front || true)
  "$vf" ptt cancel || true
  if python3 scripts/ci/pill_picture.py diff "$out/pill-before.bmp" "$out/pill-after.bmp"; then echo "PASS the pill is at $x,$y"; else echo "FAIL the pill"; bad=1; fi
  if [ -n "$front_before" ] && [ "$front_before" = "$front_during" ]; then echo "PASS the pill leaves $front_before in front"; else echo "FAIL front: '$front_before', then '$front_during'"; bad=1; fi
else
  echo "FAIL the pill was never placed"; bad=1
fi
cp "$log" "$out/voiceflow.log" || true
exit $bad

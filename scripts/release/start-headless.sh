#!/usr/bin/env bash
# Starts an unpacked package's own program and waits for its tray icon, with nothing on the screen and nothing installed.
#   scripts/release/start-headless.sh UNPACKED/usr/bin/voiceflow        (an AppImage: squashfs-root/AppRun)
# Same isolation as scripts/vf-agent (private broadway display and D-Bus), plus a throwaway HOME, because a package has
# no --headless: it runs as the installed app and writes where that one does.
set -euo pipefail
bin=$(realpath "${1:?usage: start-headless.sh PROGRAM}")
name=${bin#"$PWD"/}
home=$(mktemp -d /tmp/vf-pkg-start.XXXXXX)
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done
  sleep 0.5
  rm -rf "$home"
}
trap cleanup EXIT
fail() { echo "FAIL $name: $*" >&2; tail -30 "$home/app.log" >&2 2>/dev/null || true; exit 1; }
mkdir -m 700 "$home/run"
clean=(env -i "PATH=$PATH" "LANG=C.UTF-8" "HOME=$home" "XDG_RUNTIME_DIR=$home/run" XDG_SESSION_TYPE=tty NO_AT_BRIDGE=1)

"${clean[@]}" "$bin" doctor >"$home/doctor.json" 2>"$home/app.log" || fail "voiceflow doctor failed"
grep -q '"rows"' "$home/doctor.json" || fail "voiceflow doctor printed no rows"
echo "PASS $name: voiceflow doctor answers"

# GTK looks for the display's socket under XDG_RUNTIME_DIR, so both sides need the same one. It is ours alone, so any
# display number is free.
setsid "${clean[@]}" broadwayd -u "$home/http.sock" :40 >"$home/broadwayd.log" 2>&1 &
pids+=("$!")
sleep 1
kill -0 "${pids[0]}" 2>/dev/null || fail "no broadway display: $(cat "$home/broadwayd.log")"
setsid "${clean[@]}" GDK_BACKEND=broadway BROADWAY_DISPLAY=:40 dbus-run-session -- "$bin" >"$home/app.log" 2>&1 </dev/null &
app=$!
pids+=("$app")
for _ in $(seq 300); do
  if grep -q 'tray-ready' "$home/app.log" || ! kill -0 $app 2>/dev/null; then break; fi
  sleep 0.1
done
grep -q 'tray-ready' "$home/app.log" || fail "the app did not get as far as its tray icon"
sleep 3
kill -0 $app 2>/dev/null || fail "the app died after starting"
if grep -q panicked "$home/app.log"; then fail "the app panicked"; fi
echo "PASS $name: the app starts and keeps running"
[ -f "$home/.local/share/VoiceFlow/voiceflow.db" ] || fail "its data is not in the release folder: $(ls "$home/.local/share")"
echo "PASS $name: it is the release profile"

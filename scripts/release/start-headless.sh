#!/usr/bin/env bash
# Starts an unpacked package's own program and waits for its tray icon, with nothing on the screen and nothing installed.
#   scripts/release/start-headless.sh UNPACKED/usr/bin/voiceflow        (an AppImage: squashfs-root/AppRun)
# Same isolation as scripts/vf-agent (private broadway display and D-Bus), plus a throwaway HOME, because a package has
# no --headless: it writes its desktop file and looks for a v1 to import.
set -euo pipefail
bin=$(realpath "${1:?usage: start-headless.sh PROGRAM}")
name=$(basename "$(dirname "$(dirname "$bin")")")/$(basename "$bin")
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
clean=(env -i "PATH=$PATH" "LANG=C.UTF-8" "HOME=$home" "XDG_RUNTIME_DIR=$home/run" XDG_SESSION_TYPE=tty NO_AT_BRIDGE=1
  "VOICEFLOW_DATA_DIR=$home/data" "VOICEFLOW_V1_DB=$home/none")

"${clean[@]}" "$bin" doctor >"$home/doctor.json" 2>"$home/app.log" || fail "voiceflow doctor failed"
grep -q '"rows"' "$home/doctor.json" || fail "voiceflow doctor printed no rows"
echo "PASS $name: voiceflow doctor answers"

display=
for n in $(seq 40 99); do
  setsid broadwayd -u "$home/http.sock" ":$n" >"$home/broadwayd.log" 2>&1 &
  bw=$!
  sleep 1
  if kill -0 $bw 2>/dev/null; then pids+=("$bw"); display=:$n; break; fi # it exits when the display is taken
done
[ -n "$display" ] || fail "no broadway display: $(cat "$home/broadwayd.log")"
setsid "${clean[@]}" GDK_BACKEND=broadway "BROADWAY_DISPLAY=$display" dbus-run-session -- "$bin" >"$home/app.log" 2>&1 </dev/null &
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

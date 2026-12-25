#!/usr/bin/env bash
# A build from a checkout must share nothing with an installed VoiceFlow: no file, no name on the bus, no key and no
# autostart entry. Starts a release build and a dev build side by side in a throwaway HOME, on one private bus, does to
# the dev one what a user might, and compares. The real app starts, without --headless, because that mode skips the
# code in question. Nothing shows on a screen (broadway) and nothing of the real HOME is visible to either.
#   scripts/ci/check-isolation.sh                    builds both (features: e2e, so they can be driven)
#   scripts/ci/check-isolation.sh RELEASE DEV        two programs built that way
set -euo pipefail
cd "$(dirname "$0")/../.."
if [ $# = 0 ]; then
  target=${CARGO_TARGET_DIR:-$PWD/target}
  mkdir -p "$target/isolation"
  for channel in release dev; do # dev last: it is what the next `cargo build` wants to find
    VOICEFLOW_CHANNEL=$channel cargo build --workspace --bin voiceflow --features voiceflow/e2e
    cp "$target/debug/voiceflow" "$target/isolation/$channel"
  done
  set -- "$target/isolation/release" "$target/isolation/dev"
fi
release=$(realpath "${1:?usage: check-isolation.sh [RELEASE DEV]}")
dev=$(realpath "${2:?usage: check-isolation.sh [RELEASE DEV]}")
for tool in broadwayd dbus-daemon dbus-send python3; do
  command -v $tool >/dev/null || { echo "check-isolation: $tool is not installed" >&2; exit 2; }
done

home=$(mktemp -d /tmp/vf-isolation.XXXXXX)
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || true; done # each is the leader of its own group
  sleep 0.5
  rm -rf "$home"
}
trap cleanup EXIT
bad=0
ok() { echo "PASS $*"; }
no() { echo "FAIL $*"; bad=1; }
share=$home/.local/share
mkdir -p "$share/applications" "$home/.config/autostart" "$home/.VoiceFlow/audio" "$home/tmp"
mkdir -m 700 "$home/run"
echo "the user's v1 history" >"$home/.VoiceFlow/VoiceFlow.db"
echo "the user's v1 audio" >"$home/.VoiceFlow/audio/history_1.wav"
clean=(env -i "PATH=$PATH" LANG=C.UTF-8 "HOME=$home" "XDG_RUNTIME_DIR=$home/run" "TMPDIR=$home/tmp" XDG_SESSION_TYPE=tty
  NO_AT_BRIDGE=1 GDK_BACKEND=broadway BROADWAY_DISPLAY=:40 "DBUS_SESSION_BUS_ADDRESS=unix:path=$home/run/bus")
background() { # background LOG COMMAND...
  local log=$1
  shift
  setsid "${clean[@]}" "$@" >"$home/run/$log" 2>&1 </dev/null &
  pids+=("$!")
}
background broadwayd.log broadwayd -u "$home/run/http.sock" :40
background bus.log dbus-daemon --session --nofork --nopidfile "--address=unix:path=$home/run/bus"
sleep 1

start() { # start NAME PROGRAM
  background "$1.log" "$2"
  for _ in $(seq 150); do
    if grep -qs tray-ready "$home/run/$1.log" || ! kill -0 "${pids[-1]}" 2>/dev/null; then break; fi
    sleep 0.1
  done
  if grep -q tray-ready "$home/run/$1.log"; then ok "$1: runs"; return; fi
  no "$1: did not start beside the other one"
  tail -5 "$home/run/$1.log"
  exit 1
}
field() { python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("ok", {}).get(sys.argv[1], ""))' "$1"; }
use() { # use NAME PROGRAM: what a user might do, and what would hurt the other one
  local s
  "${clean[@]}" "$2" e2e call ping >"$home/run/$1.ping" || true
  "${clean[@]}" "$2" e2e call provider_upsert "{\"provider\":{\"id\":\"groq\",\"kind\":\"OpenAiCompatible\",\"name\":\"Groq\",\"base_url\":\"http://127.0.0.1:9\",\"default_model\":null},\"api_key\":\"key-of-$1\"}" >/dev/null || true
  s=$("${clean[@]}" "$2" e2e call get_settings | python3 -I -c '
import json, sys
s = json.load(sys.stdin)["ok"]; s["general"]["launch_at_login"] = True
print(json.dumps({"settings": s}))')
  "${clean[@]}" "$2" e2e call set_settings "$s" >"$home/run/$1.login" || true
}
# Everything in HOME but the throwaway runtime folder, the caches of the desktop's libraries, and dev's own places.
snapshot() {
  (cd "$home" && find . \( -path ./run -o -path ./tmp -o -path ./.cache -o -path ./.config/dconf -o -path ./.local/share/VoiceFlow-dev \
    -o -path ./.local/share/io.github.infiniv.VoiceFlow.Dev -o -path ./.local/share/applications/io.github.infiniv.VoiceFlow.Dev.desktop \) \
    -prune -o \( -type f -o -type l \) -exec sha256sum {} + | sort -k2)
}
open_files() { # the files in HOME that a program and its children hold open
  local p
  for p in "$1" $(pgrep -P "$1" || true); do find "/proc/$p/fd" -lname "$home/*" -printf '%l\n' 2>/dev/null || true; done |
    grep -vE "^$home/run/" | sort -u
}

start release "$release"
use release "$release"
sleep 2 # its first clean-up of old audio
before=$(snapshot)
start dev "$dev"
use dev "$dev"

rp=$(field pid <"$home/run/release.ping") dp=$(field pid <"$home/run/dev.ping")
if [ -n "$rp" ] && [ -n "$dp" ] && [ "$rp" != "$dp" ]; then ok "two programs, pid $rp and $dp"; else no "one program answers for both: '$rp' '$dp'"; exit 1; fi
for what in data_dir app_id dbus_id keyring; do
  r=$(field $what <"$home/run/release.ping") d=$(field $what <"$home/run/dev.ping")
  if [ -n "$r" ] && [ -n "$d" ] && [ "$r" != "$d" ]; then ok "$what: $r | $d"; else no "$what: '$r' | '$d'"; fi
done
names=$("${clean[@]}" dbus-send --session --print-reply --dest=org.freedesktop.DBus / org.freedesktop.DBus.ListNames | grep -o '[a-zA-Z.]*\.SingleInstance' | sort -u | wc -l)
if [ "$names" = 2 ]; then ok "each has its own name on the bus"; else no "$names single-instance names on the bus"; fi
both=$(comm -12 <(open_files "$rp") <(open_files "$dp"))
if [ -n "$(open_files "$rp")" ] && [ -z "$both" ]; then ok "no file is open in both"; else no "open in both: $both"; fi

erased=$("${clean[@]}" "$dev" e2e call reset_all '{"confirm":"RESET","models":true}' 2>&1 || true)
if [ "$erased" = '{"ok":{"left":[]}}' ]; then ok "dev: erases everything"; else no "dev: erase everything failed: $erased"; fi
"${clean[@]}" "$dev" e2e call quit >/dev/null || true
sleep 1
after=$(snapshot)
if [ "$before" = "$after" ]; then ok "nothing outside dev's own folders changed"; else
  no "the dev build changed files that are not its own:"
  diff <(echo "$before") <(echo "$after") || true
fi
entries=$(cd "$home/.config/autostart" && grep -H '^Exec=' ./* 2>/dev/null || true)
if [ "$(grep -c . <<<"$entries")" = 1 ] && grep -qF "$release" <<<"$entries"; then ok "autostart: only the release build, $entries"; else no "autostart entries: '$entries'"; fi
if grep -q '"err"' "$home/run/dev.login"; then ok "dev: says it can't start at login"; else no "dev: took the login setting: $(cut -c1-120 "$home/run/dev.login")"; fi
if grep -rqs key-of-dev "$share/VoiceFlow" || grep -rqs key-of-release "$share/VoiceFlow-dev"; then no "a key is in the other one's folder"; else ok "each keeps its own key"; fi
if [ "$("${clean[@]}" "$release" e2e call ping | field pid)" = "$rp" ]; then ok "the release build still runs"; else no "the release build is gone"; fi
"${clean[@]}" "$release" e2e call quit >/dev/null || true
if [ $bad = 0 ]; then echo "check-isolation: ok"; else echo "check-isolation: FAILED"; fi
exit $bad

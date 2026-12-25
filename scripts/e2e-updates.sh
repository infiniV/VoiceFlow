#!/usr/bin/env bash
# Updates from beginning to end: packages are listed, signed with a key made for this run and offered by a server on this
# computer, and a real AppImage of the headless app replaces itself. No other server is asked for a release, and nothing
# but the folders made here is touched. scripts/agent-e2e.sh runs it, and it runs alone; about a minute.
#   scripts/e2e-updates.sh [RESULTS_DIR]     env: VF_AGENT_BIN, CARGO_TARGET_DIR, VF_AGENT_JFK (as scripts/agent-e2e.sh)
# Needs the e2e build, python3, node, pnpm, mksquashfs, FUSE and the AppImage runtime, which is downloaded once and
# checked by hash. The new release is the same program again; its AppRun says that it is version 2.1.0.
# Prints PASS/FAIL lines; exits 0 only when all pass.
set -uo pipefail
# A file that hits its size limit is then a write error, as on a full disk, and does not kill the app.
trap '' XFSZ
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$ROOT/scripts/vf-agent
JFK=${VF_AGENT_JFK:-$HOME/.cache/voiceflow-test-models/jfk.wav}
case ${VF_AGENT_PROFILE:-dev} in dev) sub=debug ;; *) sub=$VF_AGENT_PROFILE ;; esac
REAL=$(realpath "${VF_AGENT_BIN:-${CARGO_TARGET_DIR:-$ROOT/target}/$sub/voiceflow}")
res=${1:-$(mktemp -d /tmp/vf-e2e-updates-results.XXXXXX)}
mkdir -p "$res"
work=$(mktemp -d /tmp/vf-e2e-updates.XXXXXX)
SERVER_PID=""
finish() {
  local d p
  for d in "$work"/*/data; do
    [ -f "$d/e2e/pids" ] && "$A" stop "$d" >/dev/null 2>&1
    # One that an update started is in no list of vf-agent's. It is ours if it has our folder.
    p=$(sed -nE 's/.*"pid": *([0-9]+).*/\1/p' "$d/e2e/instance.json" 2>/dev/null)
    [ -n "$p" ] && tr '\0' '\n' 2>/dev/null <"/proc/$p/environ" | grep -qx "VOICEFLOW_DATA_DIR=$d" && kill "$p" 2>/dev/null
  done
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null
  chmod -R u+w "$work" 2>/dev/null
  rm -rf "$work"
}
trap finish EXIT
pass() { echo "PASS updates.$*"; }
fail() { echo "FAIL updates.$*"; }
is() { if [ "$2" = "$3" ]; then pass "$1 :: $3${4:+, $4}"; else fail "$1 :: want '$3', got '$2'"; fi; }
give_up() { fail "$*"; exit 1; }
[ -x "$REAL" ] || give_up "preflight :: no program at $REAL"
[ -f "$JFK" ] || give_up "preflight :: no JFK clip at $JFK"
[ "$(uname -sm)" = "Linux x86_64" ] || give_up "preflight :: the stand-in release is for Linux on x86_64"

# A server that notes every request with its headers. A path says how the file comes: whole, slowly, or cut off.
cat >"$work/server.py" <<'PY'
import http.server, os, sys, time
root = sys.argv[1]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with open(f"{root}/asked", "a") as f:
            f.write(self.path + " " + " ".join(f"{k.lower()}={v}" for k, v in self.headers.items()) + "\n")
        try: body = open(root + "/www/" + os.path.basename(self.path), "rb").read()
        except OSError: return self.send_error(404)
        start = int((self.headers.get("range") or "bytes=0-")[6:].split("-")[0])
        self.send_response(206 if start else 200); self.send_header("content-length", str(len(body) - start)); self.end_headers()
        rest = body[start:]
        if self.path.startswith("/cut/"): rest = rest[: max(0, len(body) // 2 - start)]
        slow = self.path.startswith("/slow/")
        try:
            for i in range(0, len(rest), 1 << 18):
                self.wfile.write(rest[i : i + (1 << 18)])
                if slow: time.sleep(0.03)
        except OSError: pass
    def log_message(self, *a): pass
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H); print(s.server_port, flush=True); s.serve_forever()
PY
mkdir -p "$work/www"; : >"$work/asked"
python3 -I "$work/server.py" "$work" >"$work/port" 2>"$res/server.err" &
SERVER_PID=$!
for _ in $(seq 50); do [ -s "$work/port" ] && break; sleep 0.1; done
URL=http://127.0.0.1:$(cat "$work/port")
asked() { grep -c "^$1 " "$work/asked"; } # requests for a path

# Two AppImages of the program. A mark in it tells whose requests it makes: each case has a list of its own.
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/voiceflow-tools/appimage
"$ROOT/scripts/release/appimage-tools.sh" "$CACHE" runtime || give_up "appimage_runtime"
strip -o "$work/voiceflow" "$REAL"
image() { # image FILE [VERSION]
  local d
  d=$(mktemp -d "$work/image.XXXXXX")
  mkdir -p "$d/usr/bin"; ln "$work/voiceflow" "$d/usr/bin/voiceflow"
  printf '#!/bin/sh\n%sexec "$APPDIR/usr/bin/voiceflow" "$@"\n' "${2:+export VOICEFLOW_UPDATES_VERSION=$2; }" >"$d/AppRun"
  chmod +x "$d/AppRun"
  mksquashfs "$d" "$1.fs" -quiet -no-progress -root-owned -noappend -comp zstd -Xcompression-level 1 -processors 4 >/dev/null || return 1
  cat "$CACHE/runtime" "$1.fs" >"$1" && chmod +x "$1"; rm -rf "$1.fs" "$d"
}
mkdir "$work/packages"
image "$work/old.AppImage" & image "$work/packages/new.AppImage" 2.1.0 || give_up "make_appimages"
wait $!
NEW=$work/packages/new.AppImage
ln "$NEW" "$work/www/new.AppImage"
for f in a.deb a.rpm a_x64-setup.exe; do echo "$f" >"$work/packages/$f"; done

# Signed as release.yml does it, with a key that is gone when this ends.
signer() { env -u TAURI_SIGNING_PRIVATE_KEY -u TAURI_SIGNING_PRIVATE_KEY_PASSWORD pnpm -C "$ROOT/app" exec tauri signer "$@" >/dev/null 2>>"$res/signer.err"; }
manifest() { node "$ROOT/scripts/release/updater-manifest.mjs" "$@"; }
for k in ours other; do signer generate --ci -p "" -w "$work/$k.key" || give_up "make_a_key :: $(tail -1 "$res/signer.err")"; done
release() { # release NAME KEY HOW: www/NAME.json, a signed list whose files are at URL/HOW
  manifest release "$work/packages" 2.1.0 "$URL/$3" >"$work/$1.release" &&
    signer sign -f "$work/$2.key" -p "" "$work/$1.release" &&
    manifest list "$work/$1.release" "$work/$1.release.sig" "$work/$2.key.pub" >"$work/$1.list" || give_up "sign_a_release"
}
release good ours good & release slow ours slow & release cut ours cut & release forged other good
wait %3 %4 %5 2>/dev/null
at() { # at CASE LIST PERCENT: what CASE's copy is offered. Any percentage, not only the steps of the Promote workflow.
  python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); d["rollout"]["percent"]=int(sys.argv[2]); json.dump(d, open(sys.argv[3],"w"))' "$work/$2.list" "$3" "$work/www/$1.json"
}

# One copy: a folder with the AppImage as the user has it, and its data.
fresh() { # fresh CASE BUCKET [more of state.json]
  C=$1 H=$work/$1 D=$work/$1/data APP=$work/$1/VoiceFlow.AppImage
  mkdir -p "$D/updates"
  cp "$work/old.AppImage" "$APP"; chmod 775 "$APP" # its rights are kept, whatever the umask here
  echo "{\"bucket\":$2${3:-}}" >"$D/updates/state.json"
  cat >"$H/voiceflow" <<SH
#!/bin/sh
case " \$* " in *" --headless "*) ;; *) exec "$REAL" "\$@" ;; esac
[ -n "\$VF_FILE_LIMIT" ] && ulimit -f "\$VF_FILE_LIMIT"
exec "\${VF_PROGRAM:-$APP}" "\$@"
SH
  chmod +x "$H/voiceflow"
  export VF_AGENT_BIN=$H/voiceflow VF_AGENT_DATA=$D
  VOICEFLOW_UPDATES=$(python3 -I -c 'import json,sys; print(json.dumps(dict(url=sys.argv[1], key=open(sys.argv[2]).read(), version="2.0.0", tick_ms=300)))' "$URL/$C.json" "$work/ours.key.pub")
  export VOICEFLOW_UPDATES
}
begin() { "$A" start "$D" >"$H/start.txt" 2>&1 || { fail "$C.start :: $(tail -3 "$H/start.txt" | tr '\n' ' ')"; return 1; }; }
stop() { cat "$D/e2e/app.log" >>"$res/$C.log" 2>/dev/null; "$A" stop "$D" >/dev/null 2>&1; }
call() { "$A" call "$@" 2>&1; }
py() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1"; }
change() { call set_settings "$(call get_settings | py "s=d['ok']; $1; print(json.dumps({'settings': s}))")" >/dev/null; }
ready_to_look() { change "s['general']['onboarding_done']=True"; } # the app looks by itself once setup is done
# The state in one line: "Idle", "Ready 2.1.0", "Failed <why>", "Downloading paused".
state() { call updates | py '
s = d["ok"]["state"]
if isinstance(s, str): print(s)
else:
    (k, v), = s.items()
    print(k, v if isinstance(v, str) else v.get("why") or ("paused" if v.get("paused") else v.get("version")))'; }
checked() { call updates | py 'print(d["ok"]["last_check"] is not None)'; }
until_state() { # until_state PATTERN [SECONDS]: the state once it is that, or what it is at the end
  local s="" i
  for ((i = 0; i < ${2:-20} * 5; i++)); do s=$(state); [[ $s == $1 ]] && break; sleep 0.2; done
  echo "$s"
}
until_checked() { for _ in $(seq 60); do [ "$(checked)" = True ] && return; sleep 0.2; done; }
check_now() { call update_check | py 'print(d.get("err",{}).get("code","asked"))'; }
sum() { sha256sum <"$1"; }
same_as() { [ "$(sum "$APP")" = "$(sum "$1")" ] && echo yes || echo no; }
gone() { for _ in $(seq 100); do kill -0 "$1" 2>/dev/null || { echo yes; return; }; sleep 0.1; done; echo no; }
version() { call updates | py 'print(d["ok"]["version"])'; }
app_pid() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["pid"])' "$D/e2e/instance.json" 2>/dev/null; }

# Bucket 5 at 10 percent gets it by itself, installs it on quit, and does not start again. Then the new version meets a
# database from before: a copy exists before anything in it changes.
swap_on_quit() {
  fresh swap_on_quit 5; at "$C" good 10; begin || return
  ready_to_look
  is bucket_5_at_10_percent "$(until_state 'Ready*')" "Ready 2.1.0"
  is nothing_is_replaced_while_it_runs "$(same_as "$work/old.AppImage")" yes
  # Header names and values, without the parts that differ from run to run.
  is the_request_says_only_the_version "$(grep "^/$C.json " "$work/asked" | head -1 | cut -d' ' -f2- | sed -E 's/host=[0-9.:]+/host/; s/user-agent=VoiceFlow\/[0-9A-Za-z.-]+/user-agent/' | tr ' ' '\n' | grep -v '^accept' | sort | tr '\n' ' ')" "host user-agent "
  local pid
  pid=$(app_pid); call quit >/dev/null
  is quits "$(gone "$pid")" yes
  is installed_on_quit "$(same_as "$NEW") $(stat -c %a "$APP")" "yes 775"
  sleep 1
  is does_not_start_by_itself "$(pgrep -fc "$APP" || true)" 0
  is nothing_is_left_beside_it "$(ls -A "$H" | tr '\n' ' ')" "VoiceFlow.AppImage data start.txt voiceflow "
  stop
  python3 -I - "$D/voiceflow.db" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.executescript("""INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_ms, stt_model, delivery, uid, ended_at)
  VALUES ('2026-12-24T12:00:00Z', 'kept', 'kept', 'kept', 1, 4, 900, 'm', '{"Copied":{"reason":""}}', 'u', '2026-12-24T12:00:00Z');
  ALTER TABLE dictations DROP COLUMN pauses; ALTER TABLE dictations DROP COLUMN levels; ALTER TABLE dictations DROP COLUMN sent_to;
  PRAGMA user_version = 3;""")
c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
PY
  schema() { python3 -I -c 'import sqlite3,sys; print(sqlite3.connect(sys.argv[1]).execute("PRAGMA user_version").fetchone()[0])' "$1"; }
  # No room for a copy: a file is where its folder goes.
  rm -rf "$D/backups"; echo x >"$D/backups"
  begin || return
  is the_new_version_runs "$(version) $(state)" "2.1.0 Idle"
  is no_migration_without_a_backup "$(schema "$D/voiceflow.db") $(call notices | py 'print(len(d["ok"]) > 0)')" "3 True"
  stop; rm "$D/backups"
  begin || return
  is the_backup_has_the_old_history "$(schema "$D/backups/voiceflow-schema3.db") $(call history_list '{"query":{"search":"kept","offset":0,"limit":5}}' | py 'print(d["ok"]["total"])')" "3 1"
  is the_backup_comes_first "$(grep -oE 'copied the database to|store migrated from schema 3' "$D/e2e/app.log" | tr '\n' '|')" "copied the database to|store migrated from schema 3|"
  stop
}

# Bucket 50 at 10 percent waits, unless its owner asks. That one installs at once and starts the new version.
later() {
  fresh later 50; at "$C" good 10; begin || return
  ready_to_look; until_checked
  is bucket_50_at_10_percent "$(state) $(checked)" "Idle True"
  is check_now_gets_it_early "$(check_now) $(until_state 'Ready*')" "asked Ready 2.1.0"
  local old new=""
  old=$(app_pid)
  cp "$D/e2e/instance.json" "$H/before.json"
  call update_install >/dev/null
  is the_old_one_ends "$(gone "$old")" yes
  for _ in $(seq 100); do new=$(app_pid); [ -n "$new" ] && [ "$new" != "$old" ] && [ "$(version 2>/dev/null)" = 2.1.0 ] && break; sleep 0.2; done
  is install_and_restart "$(version) $(same_as "$NEW")" "2.1.0 yes"
  # `stop` knows the first one only.
  call quit >/dev/null
  is the_new_one_ends "$(gone "$new")" yes
  stop
}

# 0 percent stops everybody, also who asks, also a copy that has it downloaded and waits to be quit.
stopped() {
  fresh stopped 5; at "$C" good 0; begin || return
  ready_to_look; until_checked
  is stopped_at_0_percent "$(state)" Idle
  is stopped_for_check_now_too "$(check_now) $(until_state Nothing 5)" "asked Nothing"
  at "$C" good 100; check_now >/dev/null
  local got; got=$(until_state 'Ready*')
  at "$C" good 0; check_now >/dev/null
  is stopped_after_the_download "$got, then $(until_state Nothing 5)" "Ready 2.1.0, then Nothing"
  call quit >/dev/null; gone "$(app_pid)" >/dev/null
  is a_stopped_one_is_not_installed "$(same_as "$work/old.AppImage") $(ls "$D/updates")" "yes state.json"
  stop
}

# What must leave the old app in place and working.
refused() { # refused CASE LIST "WHY" [more of state.json] [file limit in KiB]
  fresh "$1" 0 "${4:-}"; at "$C" "$2" 100
  VF_FILE_LIMIT=${5:-} begin || return
  check_now >/dev/null
  local got pid; got=$(until_state 'Failed*' 30); pid=$(app_pid)
  is "$C" "$got" "Failed $3"
  call update_install >/dev/null
  call quit >/dev/null; gone "$pid" >/dev/null
  stop
  begin || return
  is "$C.the_old_one_works" "$(same_as "$work/old.AppImage") $(version) $(call ping | grep -c '"ok"')" "yes 2.0.0 1"
  stop
}
wrong_signature() { refused wrong_signature forged "The update is not signed by VoiceFlow, so it was refused."; }
older_version() { refused older_version good "The update server named an older version than it did before, so its answer was refused." ',"seen":"2.2.0"'; }
cut_off() { refused cut_off cut "The download was cut off. The next check goes on from there."; }
full_disk() { refused full_disk good "There is not enough room on the disk for the update." "" $((8 << 10)); }

# Somebody talks: nothing is asked, a download stops, and nothing is installed.
while_talking() {
  fresh while_talking 5; at "$C" slow 100; begin || return
  call select_model '{"id":"cohere-2-nano-q4"}' | grep -q '"ok"' || { fail "a_speech_model_for_the_take"; stop; return; }
  local m n
  talk() { m=$("$A" mark); "$A" ptt start --audio-file "$JFK" >/dev/null; "$A" wait PhaseEvent --contains Recording --since "$m" --timeout 20 >/dev/null; }
  hush() { "$A" ptt cancel >/dev/null; "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null; }
  talk; ready_to_look
  is a_take_delays_the_check "$(until_state Waiting 5) $(asked "/$C.json")" "Waiting 0"
  hush
  is it_looks_after_the_take "$(until_state 'Downloading 2*' 10) $(asked "/$C.json")" "Downloading 2.1.0 1"
  talk
  local got; got=$(until_state 'Downloading paused' 5); n=$(stat -c %s "$D"/updates/*.part); sleep 1
  is a_take_stops_the_download "$got $(($(stat -c %s "$D"/updates/*.part) - n))" "Downloading paused 0"
  hush
  is it_goes_on_after_the_take "$(until_state 'Ready*' 40) $(grep -c "^/slow/new.AppImage .*range=bytes=[1-9]" "$work/asked")" "Ready 2.1.0 1"
  talk
  is no_installation_during_a_take "$(call update_install | py 'print(d["err"]["code"])') $(same_as "$work/old.AppImage")" "busy yes"
  hush
  call meeting_start "{\"mic\":\"file:$JFK\",\"loopback\":\"file:$JFK\"}" | grep -q '"ok"' || { fail "a_meeting_starts"; stop; return; }
  is no_installation_during_a_meeting "$(call update_install | py 'print(d["err"]["code"])')" busy
  call meeting_stop >/dev/null
  call report_text | py 'sys.stdout.write(d["ok"])' >"$res/report.txt"
  is the_report_says_the_list_and_the_last_look "$(grep -cE '^Updates: stable, last looked 20[0-9-]+ [0-9:]+ UTC$' "$res/report.txt") $(grep -ci bucket "$res/report.txt")" "1 0"
  call reset_all '{"confirm":"RESET","models":false}' >/dev/null
  is erase_everything_erases_it "$(find "$D/updates" -type f 2>/dev/null | wc -l) $(state) $(checked)" "0 Idle False"
  stop
}

# The two switches. Turned off, what is ready stays where it is on quit.
switched_off() {
  fresh switched_off 5; at "$C" good 100; begin || return
  change "s['general']['updates']=False"; ready_to_look; sleep 1.5
  is off_never_looks "$(state) $(asked "/$C.json")" "Idle 0"
  change "s['general']['offline']=True"
  is offline_refuses "$(check_now) $(asked "/$C.json")" "offline 0"
  change "s['general']['offline']=False"
  is off_still_answers_check_now "$(check_now) $(until_state 'Ready*')" "asked Ready 2.1.0"
  local pid; pid=$(app_pid); call quit >/dev/null; gone "$pid" >/dev/null
  is off_installs_nothing_on_quit "$(same_as "$work/old.AppImage")" yes
  stop
}

# From a deb or rpm it can only say so. A test or dev build has no updater at all.
other_copies() {
  fresh other_copies 5; at "$C" good 100
  VF_PROGRAM=$REAL begin || return
  ready_to_look
  is a_package_says_it_is_there "$(until_state 'Available*') $(call updates | py 'print(d["ok"]["state"]["Available"]["link"])')" "Available 2.1.0 https://github.com/infiniV/VoiceFlow/releases/tag/v2.1.0"
  is a_package_downloads_nothing "$(ls "$D/updates")" state.json
  stop
  rm -rf "$D/updates"; n=$(asked "/$C.json")
  unset VOICEFLOW_UPDATES
  VF_PROGRAM=$REAL begin || return
  sleep 1
  is a_test_build_never_looks "$(state) $(check_now) $(($(asked "/$C.json") - n)) $(ls "$D/updates" 2>/dev/null | wc -l)" "Off NotInstalled updates_off 0 0"
  stop
}

cases=${VF_CASES:-while_talking swap_on_quit later stopped cut_off full_disk wrong_signature older_version switched_off other_copies}
for c in $cases; do
  # Beside each other: each has its own folder, display, bus and list, and mostly waits.
  ("$c") >"$res/$c.txt" 2>"$res/$c.err" &
  sleep 0.1
  while [ "$(jobs -rp | grep -vcx "$SERVER_PID")" -ge 4 ]; do sleep 0.2; done
done
for p in $(jobs -rp | grep -vx "$SERVER_PID"); do wait "$p"; done
bad=0
for c in $cases; do
  cat "$res/$c.txt"
  if grep -q '^FAIL' "$res/$c.txt" || ! grep -q '^PASS' "$res/$c.txt"; then bad=1; fi
done
exit $bad

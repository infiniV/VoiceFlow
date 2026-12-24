#!/usr/bin/env bash
# A bad file never stops the app from starting. Starts the headless app on damaged copies of one small data folder and
# asks it what is left. Needs no speech model. scripts/agent-e2e.sh runs it; about 20 s on its own.
#   scripts/e2e-data.sh [RESULTS_DIR]      env: VF_AGENT_BIN, CARGO_TARGET_DIR (as scripts/vf-agent); VF_CASES="a b" for some
# Prints PASS/FAIL lines; exits 0 only when all pass.
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$ROOT/scripts/vf-agent
export VF_AGENT_MODELS=0
res=${1:-$(mktemp -d /tmp/vf-e2e-data-results.XXXXXX)}
mkdir -p "$res"
work=$(mktemp -d /tmp/vf-e2e-data.XXXXXX)
finish() {
  local d
  for d in "$work"/*/; do [ -f "$d/e2e/pids" ] && "$A" stop "$d" >/dev/null 2>&1; done
  chmod -R u+w "$work" 2>/dev/null
  rm -rf "$work"
}
trap finish EXIT

pass() { echo "PASS $*"; }
fail() { echo "FAIL $*"; }
start() { "$A" start "$D" >"$D.start" 2>&1 || { fail "data.$name" "the app did not start: $(tail -2 "$D.start" | tr '\n' ' ')"; return 1; }; }
stop() { "$A" stop "$D" >/dev/null 2>&1; }
call() { VF_AGENT_DATA=$D "$A" call "$@"; }
query() { python3 -I -c 'import sqlite3,sys
for row in sqlite3.connect(sys.argv[1]).execute(sys.argv[2]): print(*row, sep="|")' "$D/$1" "$2"; }
script() { python3 -I -c 'import sqlite3,sys
c = sqlite3.connect(sys.argv[1]); c.executescript(sys.argv[2]); c.execute("PRAGMA wal_checkpoint(TRUNCATE)"); c.close()' "$D/$1" "$2"; }
# What the user has now: number of takes, words and meetings, the look, how long history is kept, and what they are told.
state() {
  { call history_list '{"query":{"search":null,"offset":0,"limit":0}}'; call dictionary_list; call recordings_list; call get_settings; call notices; } |
    python3 -I -c '
import json, sys
h, w, m, s, n = [json.loads(l).get("ok") for l in sys.stdin]
print("takes=%d words=%d meetings=%d look=%s keep=%s told=%d" % (len(h["items"]), len(w), len(m), s["ui"]["theme"], s["history"]["retention"], len(n or [])))
for line in n or []: print(line)' 2>&1
}
expect() { # expect "first line of state" [text the notice has]
  local got
  got=$(state)
  if [ "$(head -1 <<<"$got")" = "$1" ] && grep -qF -- "${2:-}" <<<"$got"; then pass "data.$name :: $(tr '\n' ' ' <<<"$got")"; else
    fail "data.$name :: want $1 ${2:+and \"$2\"}, got $(tr '\n' ' ' <<<"$got")"
  fi
}
sum() { sha256sum <"$D/${1:-voiceflow.db}"; }
same() { if [ "$2" = "$3" ]; then pass "data.$name.$1"; else fail "data.$name.$1 :: '$2' is not '$3'"; fi; }

FULL="takes=3 words=2 meetings=2 look=Dark keep=Days90"

unknown_setting() {
  script voiceflow.db "UPDATE settings SET json = json_set(json, '\$.future', json('{\"a\":1}'), '\$.ui.sparkle', 9)"
  start && expect "$FULL told=0"
}
wrong_setting() {
  script voiceflow.db "UPDATE settings SET json = json_set(json, '\$.ui.reduced_motion', 'Sometimes', '\$.stt.language', 7)"
  start || return
  expect "$FULL told=1" "language"
  same old_settings_kept "$(cat "$D"/settings-*.json 2>/dev/null | grep -c Sometimes)" 1
  stop && start && expect "$FULL told=0"
}
unreadable_settings() {
  script voiceflow.db "UPDATE settings SET json = '{ not json'"
  start && expect "takes=3 words=2 meetings=2 look=System keep=Forever told=1" "settings"
}
unknown_row_values() {
  script voiceflow.db "UPDATE dictations SET outcome = '\"Teleported\"', delivery = '{\"Beamed\":1}' WHERE id = 1;
    UPDATE recordings SET state = '\"Archived\"', transcript_state = '\"Dreaming\"', sources = '[\"Webcam\"]' WHERE id = 1;
    UPDATE recording_segments SET speaker = '\"Robot\"';
    INSERT INTO dictionary (term, kind, source, status, created_at) VALUES ('x', '\"Emoji\"', '\"Manual\"', '\"Active\"', 'then');
    INSERT INTO rules (pattern, mode, replace, phase, status) VALUES ('x', '\"Fuzzier\"', 'y', '\"Both\"', '\"Active\"');
    INSERT INTO providers (id, kind, name, base_url) VALUES ('odd', '\"Telepathy\"', 'Odd', 'http://127.0.0.1:9')"
  start && expect "$FULL told=0"
}
newer_database() {
  script voiceflow.db "CREATE TABLE tomorrow (x); PRAGMA user_version = 99"
  local before
  before=$(sum)
  start || return
  expect "takes=0 words=2 meetings=0 look=Dark keep=Days90 told=1" "newer VoiceFlow"
  stop
  same left_alone "$(sum)" "$before"
  # Meanwhile a take was made; then the user updates and the old history opens again.
  local side
  side=$(cd "$D" && ls voiceflow-*.db | head -1)
  script "$side" "INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_ms, stt_model, delivery, uid, ended_at)
    VALUES ('2026-12-24T12:00:00Z', 'meanwhile', 'meanwhile', 'meanwhile', 1, 9, 900, 'm', '{\"Copied\":{\"reason\":\"\"}}', 'mean', '2026-12-24T12:00:00Z')"
  script voiceflow.db "DROP TABLE tomorrow; PRAGMA user_version = $VERSION"
  name=newer_database_then_update
  start && expect "takes=4 words=2 meetings=2 look=Dark keep=Days90 told=0"
}
failed_migration() {
  # It says version 3 and already has a column that version 4 adds.
  script voiceflow.db "PRAGMA user_version = 3"
  local before
  before=$(sum)
  start || return
  expect "takes=0 words=2 meetings=0 look=Dark keep=Days90 told=1" "next start"
  stop
  same left_alone "$(sum)" "$before"
  same version_kept "$(query voiceflow.db 'PRAGMA user_version')" 3
  # Every column that a version after 3 adds to a table has to go here, or the next start fails as well.
  script voiceflow.db "ALTER TABLE dictations DROP COLUMN pauses; ALTER TABLE dictations DROP COLUMN levels;
    ALTER TABLE dictations DROP COLUMN sent_to"
  name=failed_migration_then_ok
  start && expect "$FULL told=0"
  same copy_from_before "$(query backups/voiceflow-schema3.db 'SELECT count(*) FROM dictations')" 3
}
damaged_database() {
  python3 -I -c 'import sys; f = open(sys.argv[1], "r+b"); f.write(b"\0" * 100)' "$D/voiceflow.db"
  start || return
  expect "takes=0 words=0 meetings=0 look=System keep=Forever told=1" "damaged"
  same kept "$(cd "$D" && ls voiceflow-damaged-*.db | wc -l)" 1
}
partly_damaged_database() {
  # The page that holds the meetings is gone; everything else can still be read.
  python3 -I -c '
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
page, size = c.execute("SELECT rootpage FROM sqlite_master WHERE name = ?", ["recordings"]).fetchone()[0], c.execute("PRAGMA page_size").fetchone()[0]
c.close()
with open(sys.argv[1], "r+b") as f: f.seek((page - 1) * size); f.write(b"\xff" * size)' "$D/voiceflow.db"
  start && expect "takes=3 words=2 meetings=0 look=Dark keep=Days90 told=1" "damaged"
}
read_only_folder() {
  mkdir -p "$D/e2e" # the harness writes its own logs there
  chmod 500 "$D" "$D"/{models,takes,recordings,audio,exports,logs}
  start || return
  expect "takes=0 words=2 meetings=0 look=Dark keep=Days90 told=1" "can't write to $D"
  stop
  chmod 700 "$D" "$D"/{models,takes,recordings,audio,exports,logs}
  name=read_only_folder_then_ok
  start && expect "$FULL told=0"
}

v1_import() {
  local v1=$D.v1 before
  mkdir -p "$v1/audio" "$v1/recordings"
  echo "sound of v1" >"$v1/audio/history_1.wav"
  echo "sound of a meeting" >"$v1/recordings/1.wav"
  python3 -I -c 'import sqlite3,sys
c = sqlite3.connect(sys.argv[1]); c.executescript("""
CREATE TABLE history (id INTEGER PRIMARY KEY, text TEXT, char_count INT, word_count INT, created_at TEXT, audio_relpath TEXT, audio_duration_ms INT);
INSERT INTO history VALUES (1, "from version one", 16, 3, "2026-06-01T10:00:00", "audio/history_1.wav", 900);
CREATE TABLE recordings (id INTEGER PRIMARY KEY, title TEXT, audio_relpath TEXT, audio_channels INT, sources TEXT, created_at TEXT);
INSERT INTO recordings VALUES (1, "old meeting", "recordings/1.wav", 1, "[]", "2026-06-01T10:00:00");"""); c.close()' "$v1/VoiceFlow.db"
  before=$(cd "$v1" && find . -type f -exec sha256sum {} + | sort)
  export VOICEFLOW_V1_DB=$v1/VoiceFlow.db
  start || return
  same not_by_itself "$(call v1_waiting | tr -d ' ')" '{"ok":true}'
  expect "$FULL told=0"
  same copied "$(call import_v1 | tr -d ' ')" '{"ok":{"dictations":1,"meetings":1}}'
  expect "takes=4 words=2 meetings=3 look=Dark keep=Days90 told=0"
  same only_once "$(call v1_waiting | tr -d ' ')" '{"ok":false}'
  same audio_is_ours "$(cat "$D"/audio/v1-* "$D"/recordings/v1-* | wc -l)" 2
  # An older 2.0 pointed at v1's own files. Those, a path with .. and a link out of the folder stay when all is erased.
  ln -s "$v1/recordings/1.wav" "$D/recordings/link.wav"
  script voiceflow.db "UPDATE dictations SET audio_path = '$v1/audio/history_1.wav' WHERE id = 1;
    UPDATE dictations SET audio_path = '../$(basename "$v1")/audio/history_1.wav' WHERE id = 2;
    UPDATE recordings SET audio_path = 'recordings/link.wav' WHERE id = 1;
    UPDATE recordings SET audio_path = '$v1/recordings/1.wav' WHERE id = 2"
  call recording_delete '{"id":2}' >/dev/null
  call history_delete '{"id":1}' >/dev/null
  # The link is named: what it leads to is still there.
  same erased "$(call reset_all '{"confirm":"RESET","models":false}' | grep -c '"left": *\["The recordings of your meetings were partly links[^"]*"\]')" 1
  expect "takes=0 words=0 meetings=0 look=System keep=Forever told=0"
  same ours_are_gone "$(ls "$D/audio" "$D/recordings" | grep -c v1-)" 0
  same v1_untouched "$(cd "$v1" && find . -type f -exec sha256sum {} + | sort)" "$before"
}

# The folder every case starts from.
name=seed D=$work/seed
start || exit 1
call set_settings "$(call get_settings | python3 -I -c '
import json, sys
s = json.load(sys.stdin)["ok"]; s["ui"]["theme"] = "Dark"; s["history"]["retention"] = "Days90"; s["general"]["onboarding_done"] = True
print(json.dumps({"settings": s}))')" >/dev/null
stop
VERSION=$(query voiceflow.db 'PRAGMA user_version')
export VERSION
script voiceflow.db "
INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_ms, stt_model, delivery, uid, ended_at)
SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-' || value || ' hours'), 'take ' || value, 'take ' || value, 'take ' || value, 2, 6, 900, 'm',
  '{\"Copied\":{\"reason\":\"\"}}', 'u' || value, strftime('%Y-%m-%dT%H:%M:%SZ', 'now') FROM json_each('[1,2,3]');
INSERT INTO dictionary (term, heard_as, kind, source, status, created_at) VALUES ('Tauri', '[\"tory\"]', '\"Replacement\"', '\"Manual\"', '\"Active\"', 'then'),
  ('Kubernetes', '[]', '\"Vocab\"', '\"Manual\"', '\"Active\"', 'then');
INSERT INTO rules (entry_id, pattern, mode, replace, phase, status) VALUES (1, 'tory', '\"WordCi\"', 'Tauri', '\"Both\"', '\"Active\"');
INSERT INTO recordings (title, audio_path, channels, sources, state, transcript_state, summary_state, created_at, updated_at)
SELECT value, 'recordings/' || value || '.wav', 2, '[\"Mic\",\"Loopback\"]', '\"Finished\"', '\"Done\"', '\"Idle\"', '2026-12-24', '2026-12-24' FROM json_each('[\"one\",\"two\"]');
INSERT INTO recording_segments (recording_id, start_ms, end_ms, speaker, text) VALUES (1, 0, 900, '\"Me\"', 'hello')"
rm -rf "$D/e2e" "$D/logs"/*

cases=${VF_CASES:-unknown_setting wrong_setting unreadable_settings unknown_row_values newer_database failed_migration damaged_database partly_damaged_database read_only_folder v1_import}
for name in $cases; do
  cp -a "$work/seed" "$work/$name"
  # Beside each other: each has its own folder, display and bus, and mostly waits.
  (D=$work/$name; "$name"; stop; cp "$D/e2e/app.log" "$res/data-$name.log" 2>/dev/null) >"$res/data-$name.txt" 2>&1 &
  [ "$(jobs -rp | wc -l)" -lt 4 ] || wait -n
done
wait
bad=0
for name in $cases; do
  cat "$res/data-$name.txt"
  if grep -q '^FAIL' "$res/data-$name.txt" || ! grep -q '^PASS' "$res/data-$name.txt"; then bad=1; fi
done
exit $bad

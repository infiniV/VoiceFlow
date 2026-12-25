#!/usr/bin/env bash
# Headless end-to-end loop for agents (no window, tray, focus change, keystroke, clipboard or sound).
#   scripts/agent-e2e.sh              every part
#   scripts/agent-e2e.sh PART...      only these
#   scripts/agent-e2e.sh --list       their names
# Each part is scripts/e2e/PART.sh and starts an instance of its own, so any of them runs alone and in any order:
#   data        starts the app on damaged data folders (scripts/e2e-data.sh)
#   privacy     staying offline, the problem report and "Erase everything" (scripts/e2e-privacy.sh)
#   updates     updates an AppImage (scripts/e2e-updates.sh)
#   words       dictates the JFK clip into the file sink, corrects it, accepts the suggested spelling, dictates again
#   keys        the hotkey (tap, hold, slow press) and AI cleanup
#   delivery    which window gets the text, long texts, file names
#   takes       loses takes in every way (noise, cancel, missed speech) and finds them in history
#   mic         the microphone path, and a kill in the middle of a take
#   long        a take longer than one decode, and one that starts during a paste
#   meeting     records a file-backed meeting (mic = silence, loopback = JFK) and transcribes it, deletes its folder and
#               fills its disk while it records, and kills the app twice in the middle of a transcript
#   worker      dictates beside a long transcript, and with the speech worker killed, stopped and unloaded
#   setup       setup is not done and the speech model comes late
#   desktops    one instance for each way GNOME and KDE can paste, or not
#   isolation   a dev build beside a release build (scripts/ci/check-isolation.sh), unless the build is skipped
#
# Env: VF_AGENT_SKIP_BUILD=1 reuse the binary; VF_AGENT_KEEP=1 keep the data dirs; VF_AGENT_JOBS=N parts at the same time
# (default 1; on 4 cores or less more of them fail for lack of time); VF_AGENT_RESULTS results root (default
# /tmp/vf-agent-results); plus scripts/vf-agent's (CARGO_TARGET_DIR, VF_AGENT_PROFILE, models).
# Prints PASS/FAIL lines, writes $RES/summary.txt, stops only the PIDs it started, exits 0 only when all pass.
set -uo pipefail
# A file that hits its size limit is then a write error, as on a full disk, and does not kill the app (meeting).
trap '' XFSZ
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$ROOT/scripts/vf-agent
JFK=${VF_AGENT_JFK:-$HOME/.cache/voiceflow-test-models/jfk.wav}
ALL=(privacy words data updates keys delivery takes mic long meeting worker setup desktops isolation)
# These run with nothing beside them. privacy and words look at the live words, which the app leaves out on a computer that
# is too busy for them; isolation builds the program again, so nothing may be running it, and is last.
ALONE=" privacy words isolation "
[ "${1:-}" = --list ] && { printf '%s\n' "${ALL[@]}"; exit; }
for part in "$@"; do
  [[ " ${ALL[*]} " == *" $part "* ]] || { echo "agent-e2e: no part \"$part\", see --list" >&2; exit 2; }
done
PARTS=()
for part in "${ALL[@]}"; do [[ $# = 0 || " $* " == *" $part "* ]] && PARTS+=("$part"); done

RUN=${VF_AGENT_RESULTS:-/tmp/vf-agent-results}/$(date +%Y%m%d-%H%M%S)-$$
mkdir -p "$RUN"
stop_here() { echo "FAIL $*" | tee -a "$RUN/summary.txt"; echo "AGENT E2E FAIL"; exit 1; }
if [ "${VF_AGENT_SKIP_BUILD:-0}" != 1 ] && [ "${PARTS[*]}" != isolation ]; then
  "$A" build >"$RUN/build.log" 2>&1 || { tail -30 "$RUN/build.log"; stop_here "build :: see $RUN/build.log"; }
fi
[ -f "$JFK" ] || stop_here "preflight :: no JFK clip at $JFK"

# shellcheck disable=SC2034 # scripts/e2e/lib.sh reads them
run_part() { # run_part <part>, in a shell of its own, so nothing of it reaches the next one
  PART=$1 RES=$RUN/$1 FAILED=0 ENDED=0 SECONDS=0
  SUMMARY=$RES/summary.txt
  export VF_AGENT_DATA=""
  mkdir -p "$RES"
  : >"$SUMMARY"
  # shellcheck source=scripts/e2e/lib.sh
  . "$ROOT/scripts/e2e/lib.sh"
  trap 'finish' EXIT
  # shellcheck source=/dev/null
  . "$ROOT/scripts/e2e/$PART.sh"
  ENDED=1
}
JOBS=${VF_AGENT_JOBS:-1}
bad=()
declare -A part_of=()
trap '[ ${#part_of[@]} = 0 ] || kill "${!part_of[@]}" 2>/dev/null; wait; exit 130' INT TERM
reap() { # waits for one part and prints its lines, so they stay together
  local pid rc=0
  wait -n -p pid "${!part_of[@]}" || rc=$?
  [ $rc = 0 ] || bad+=("${part_of[$pid]}")
  cat "$RUN/${part_of[$pid]}.out"
  unset "part_of[$pid]"
}
drain() { while [ ${#part_of[@]} -gt 0 ]; do reap; done; }
for part in "${PARTS[@]}"; do
  while [ ${#part_of[@]} -ge "$JOBS" ]; do reap; done
  [[ $ALONE != *" $part "* ]] || drain
  (run_part "$part") >"$RUN/$part.out" 2>&1 &
  part_of[$!]=$part
  [[ $ALONE != *" $part "* ]] || drain
done
drain
for part in "${PARTS[@]}"; do cat "$RUN/$part/summary.txt"; done >"$RUN/summary.txt"
if [ ${#bad[@]} = 0 ]; then verdict="AGENT E2E PASS"; else verdict="AGENT E2E FAIL (${bad[*]})"; fi
echo "$verdict" | tee -a "$RUN/summary.txt"
echo "results: $RUN/summary.txt"
[ ${#bad[@]} = 0 ]

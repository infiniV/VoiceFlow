# shellcheck shell=bash
# It calls the app's own commands too, so it goes stale when one of them changes. Only CI used to run it.
if [ "${VF_AGENT_SKIP_BUILD:-0}" = 1 ]; then
  say "INFO isolation not run: it needs builds of its own"
elif "$ROOT/scripts/ci/check-isolation.sh" >"$RES/isolation.log" 2>&1; then
  pred PASS isolation "$(grep -c '^PASS' "$RES/isolation.log") checks of a dev build beside a release build"
else
  pred FAIL isolation "$(grep '^FAIL' "$RES/isolation.log" || tail -3 "$RES/isolation.log")"
fi

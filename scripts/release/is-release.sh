#!/usr/bin/env bash
# Was this program built for the release profile? A dev build in a package would start with an empty history and could not
# start at login (crates/vf-core/src/profile.rs).
#   scripts/release/is-release.sh PROGRAM
set -euo pipefail
program=${1:?usage: is-release.sh PROGRAM}
[ -f "$program" ] || { echo "is-release: no file $program" >&2; exit 2; }
if LC_ALL=C grep -qaF voiceflow-channel=release "$program" && ! LC_ALL=C grep -qaF voiceflow-channel=dev "$program"; then exit 0; fi
echo "is-release: $program is a dev build; build it with VOICEFLOW_CHANNEL=release" >&2
exit 1

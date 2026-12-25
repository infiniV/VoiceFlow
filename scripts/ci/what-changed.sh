#!/usr/bin/env bash
# Prints `code=false` when a pull request changes nothing but pages, so that ci.yml can leave out what builds the program;
# `code=true` for everything else, also when it can't tell. The lints of the pages themselves always run.
#   scripts/ci/what-changed.sh >> "$GITHUB_OUTPUT"      in a checkout of the merge commit with its parents
#   scripts/ci/what-changed.sh --self-test
set -euo pipefail
only_pages() { # reads paths; no path at all is not "only pages"
  awk '{ n++ } !/^docs\/|\.md$/ { other = 1 } END { exit !(n && !other) }'
}
if [ "${1:-}" = --self-test ]; then
  yes() { printf '%s\n' "$@" | only_pages || { echo "what-changed: pages, but not seen as such: $*" >&2; exit 1; }; }
  no() { if printf '%s\n' "$@" | only_pages; then echo "what-changed: more than pages: $*" >&2; exit 1; fi; }
  yes README.md; yes docs/v2/LOG.md docs/a.png .claude/skills/verify-voiceflow/SKILL.md
  no docs/v2/LOG.md crates/vf-core/src/lib.rs; no Cargo.lock; no .github/workflows/ci.yml; no app/docs/x.ts; no mds.rs
  if only_pages </dev/null; then echo "what-changed: nothing changed is not pages" >&2; exit 1; fi
  echo "what-changed: ok"
  exit
fi
code=true
# The whole pull request against its base, not the last push: a page after a change of code must not hide that change.
if [ "${GITHUB_EVENT_NAME:-}" = pull_request ] && files=$(git diff --name-only --no-renames HEAD^1 HEAD) && only_pages <<<"$files"; then code=false; fi
echo "code=$code"

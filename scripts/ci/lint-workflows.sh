#!/usr/bin/env bash
# Checks .github/workflows: actionlint, then this repository's own rules. Runs the same here and in CI.
#   scripts/ci/lint-workflows.sh [DIR]      DIR defaults to .github/workflows
# actionlint is a pinned release binary, checked by hash and kept in ~/.cache/voiceflow-tools.
set -euo pipefail
cd "$(dirname "$0")/../.."
dir=${1:-.github/workflows}
VERSION=1.7.12
SHA=8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8 # actionlint_1.7.12_linux_amd64.tar.gz
cache=${XDG_CACHE_HOME:-$HOME/.cache}/voiceflow-tools
tarball=$cache/actionlint_${VERSION}_linux_amd64.tar.gz
mkdir -p "$cache"
if ! echo "$SHA  $tarball" | sha256sum -c --quiet - >/dev/null 2>&1; then
  curl -fsSL --retry 3 -o "$tarball" \
    "https://github.com/rhysd/actionlint/releases/download/v$VERSION/actionlint_${VERSION}_linux_amd64.tar.gz"
  echo "$SHA  $tarball" | sha256sum -c --quiet -
fi
tool=$(mktemp -d)
trap 'rm -rf "$tool"' EXIT
tar xzf "$tarball" -C "$tool" actionlint
"$tool/actionlint" "$dir"/*.yml
echo "actionlint $VERSION: ok"

VF_E2E_PARTS=$(scripts/agent-e2e.sh --list) python3 -I - "$dir"/*.yml <<'P'
import os, re, sys, yaml
from pathlib import Path

# GitHub's standard runners, free for a public repository. Larger ones (more cores, a GPU) and those of other companies
# cost money also here. "-latest" moves by itself, so it is not in the list.
FREE = {"ubuntu-24.04", "windows-2025", "macos-15", "macos-26", "macos-15-intel"}


def runners(job):
    """Every value `runs-on` can have; a value that can't be read from the file stays as it is written."""
    on = job.get("runs-on")
    values = on if isinstance(on, list) else [on]
    if len(values) == 1 and (m := re.fullmatch(r"\$\{\{\s*matrix\.([\w-]+)\s*\}\}", str(on))):
        matrix = (job.get("strategy") or {}).get("matrix")
        if isinstance(matrix, dict):
            include = matrix.get("include") or []
            axis = matrix.get(m[1]) or []
            if isinstance(axis, list) and isinstance(include, list):
                return axis + [one[m[1]] for one in include if m[1] in one] or values
    return values


bad = []
for path in map(Path, sys.argv[1:]):
    text = path.read_text()
    flow = yaml.safe_load(text)
    on = flow[True]  # YAML 1.1 reads the key `on` as true
    events = set(on if isinstance(on, (dict, list)) else [on])
    fail = lambda msg: bad.append(f"{path.name}: {msg}")
    for n, line in enumerate(text.splitlines(), 1):
        m = re.match(r"\s*(?:-\s*)?uses:\s*(\S+)(.*)", line)
        if m and not m[1].startswith("./") and not (re.search(r"@[0-9a-f]{40}$", m[1]) and re.match(r"\s+# \S", m[2])):
            fail(f"line {n}: pin the action by commit hash, with its version in a comment: {m[1]}")
    if ((flow.get("defaults") or {}).get("run") or {}).get("shell") != "bash":
        fail("no top-level `defaults: run: shell: bash`; the default shell ignores a failure on the left of a pipe")
    if "permissions" not in flow:
        fail("no top-level permissions")
    elif any(v == "write" for v in (flow["permissions"] or {}).values()):
        fail("write permission for every job; give it to the one job that needs it")
    if "pull_request_target" in events:
        fail("pull_request_target runs with secrets on code from a stranger")
    if "pull_request" in events and "secrets." in text:
        fail("a pull request build may not need a secret")
    if path.stem in ("release", "promote") and events != {"workflow_dispatch"}:
        fail(f"starts on {sorted(events)}; releases are started by hand only")
    if path.stem == "release" and "!contains(needs.*.result, 'cancelled')" not in flow["jobs"]["sign"]["if"]:
        fail("job sign also runs when a build was cancelled, so a release could miss files")
    if path.stem == "promote":
        inputs = on["workflow_dispatch"]["inputs"]
        if inputs["percent"]["options"] != ["5", "25", "100"] or "stop" not in inputs["action"]["options"]:
            fail("a release goes to 5, 25, 100 percent, and can be stopped")
    for name, job in flow["jobs"].items():
        if "timeout-minutes" not in job:
            fail(f"job {name} has no timeout-minutes")
        if paid := [str(one) for one in runners(job) if not isinstance(one, str) or one not in FREE]:
            fail(f"job {name} runs on {', '.join(paid)}, which is not in the list of free runners")
        if any("rust-cache@" in step.get("uses", "") for step in job.get("steps", [])) and "-DGGML_NATIVE=OFF" not in str((flow.get("env") or {}).get("CMAKE_ARGS")):
            fail(f"job {name} caches builds, but the speech library in them fits only the processor that built it; set CMAKE_ARGS: -DGGML_NATIVE=OFF for the workflow")
        for step in job.get("steps", []):
            if "actions/upload-artifact@" in step.get("uses", "") and path.stem != "release" and not 1 <= int((step.get("with") or {}).get("retention-days", 90)) <= 7:
                fail(f"job {name} keeps its files longer than a week; give upload-artifact a retention-days of 7 or less")
        # A runner lacks some tools the end-to-end scripts call, and a build only finds out after half an hour.
        steps = [step.get("run", "") for step in job.get("steps", [])]
        runs = "\n".join(steps)
        if "scripts/agent-e2e.sh" in runs:
            if "scripts/ci/linux-packages.sh install" in runs:
                runs += Path("scripts/ci/linux-packages.sh").read_text()
            words = set(runs.split())
            if missing := {"strace", "squashfs-tools", "fuse3", "tmux", "dbus", "python3-numpy"} - words:
                fail(f"job {name} runs agent-e2e.sh and does not install {', '.join(sorted(missing))}")
            # Split over a matrix, the parts have to add up to the whole.
            if any("scripts/agent-e2e.sh ${{ matrix.parts }}" in run for run in steps):
                parts = sorted(part for one in job["strategy"]["matrix"]["include"] for part in one["parts"].split())
                if parts != sorted(os.environ["VF_E2E_PARTS"].split()):
                    fail(f"job {name} does not run every part of scripts/agent-e2e.sh --list once, it runs {' '.join(parts)}")
        # One job to look at: it has to know all the others, or a red one stays unseen.
        if name == "result" and set(job["needs"]) != set(flow["jobs"]) - {name}:
            fail(f"job result does not wait for {', '.join(sorted(set(flow['jobs']) - {name} - set(job['needs'])))}")
        writes = [k for k, v in (job.get("permissions") or {}).items() if v == "write"]
        if writes and not job.get("environment"):
            fail(f"job {name} can write {writes} without an environment a person approves")
print("\n".join(bad) if bad else "workflow rules: ok")
sys.exit(bool(bad))
P

#!/usr/bin/env bash
# Type-checks the whole workspace for Windows and macOS on this machine, with clippy and warnings as errors:
#   scripts/ci/cross-check.sh [TARGET...]     default: x86_64-pc-windows-msvc aarch64-apple-darwin
# Needs the targets' standard libraries: rustup target add TARGET.
# It does not link and it compiles no C. A stand-in answers for the C compiler and writes empty files, so a pass says that
# the Rust code fits together, not that the program builds or runs there. CI and live-desktop.yml say that.
# The empty files stay in target/cross, and no compiler cache is used, so a real build never meets them.
set -euo pipefail
cd "$(dirname "$0")/../.."
targets=("$@")
[ $# -gt 0 ] || targets=(x86_64-pc-windows-msvc aarch64-apple-darwin)
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CMAKE_C_COMPILER_LAUNCHER CMAKE_CXX_COMPILER_LAUNCHER
export CARGO_TARGET_DIR=$PWD/target/cross
tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT
cat >"$tools/cc" <<'PY'
#!/usr/bin/env python3
import os, sys
args = sys.argv[1:]
if "-E" in args or "/E" in args:
    sys.exit(0)
if {"--version", "-v", "-dumpversion"} & set(args):
    print("clang version 19.0.0")
    sys.exit(0)
out = []
for arg, after in zip(args, args[1:] + [""]):
    if arg in ("-o", "/fo", "-fo"):
        out.append(after)
    elif arg[:3] in ("-Fo", "/Fo") and len(arg) > 3:
        out.append(arg[3:].lstrip(":"))
    elif arg[:5].lower() in ("/out:", "-out:"):
        out.append(arg[5:])
if not out and os.path.basename(sys.argv[0]) == "ar":
    out = [a for a in args if a.endswith((".a", ".lib"))][:1]
for path in filter(None, out):
    open(path, "ab").close()
PY
chmod +x "$tools/cc"
ln -s cc "$tools/ar"
# tauri-build compiles the Windows icon with this one, found on PATH. Nothing else may be there: Rust's build scripts are
# linked with this machine's own cc.
mkdir "$tools/path"
ln -s ../cc "$tools/path/llvm-rc"
export PATH=$tools/path:$PATH SDKROOT=/nonexistent MACOSX_DEPLOYMENT_TARGET=14.6
installed=$(rustup target list --installed)
for t in "${targets[@]}"; do
  grep -qx "$t" <<<"$installed" || { echo "cross-check: rustup target add $t" >&2; exit 2; }
  u=${t//-/_}
  export "CC_$u=$tools/cc" "CXX_$u=$tools/cc" "AR_$u=$tools/ar"
  check() {
    echo "== $t: $*"
    # The override leaves out the build of transcribe.cpp.
    cargo clippy --locked --keep-going --target "$t" --config "target.$t.transcribe.rustc-link-search=[]" "$@" -- -D warnings
  }
  check --workspace --all-targets
  check -p voiceflow --all-targets --features e2e
  check -p voiceflow --no-default-features
done
echo "cross-check: ok (${targets[*]})"

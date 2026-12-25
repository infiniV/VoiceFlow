# Working on VoiceFlow

VoiceFlow 2.0 is a [Tauri](https://tauri.app) app: Rust in `crates/` and `app/src-tauri/`, React in `app/src/`.
[docs/architecture.md](docs/architecture.md) says how the parts fit. [docs/README.md](docs/README.md) says what else is
written down.

**A build from a checkout never touches your real history.** It is "VoiceFlow Dev", with a folder, keys and an orange tray
icon of its own, and it never starts at login. On Linux it adds an entry with that name to your launcher. Only
`VOICEFLOW_CHANNEL=release` makes a build that opens the folder of an installed VoiceFlow.

## What you need

- Rust, stable, 1.88 or newer, with `clippy` and `rustfmt` ([rustup.rs](https://rustup.rs))
- Node 24 and [pnpm](https://pnpm.io)
- Plan for 15 GB of free disk space
- On Linux, these system packages:

**Ubuntu 24.04** (what the CI installs, and what the end-to-end tests need):

```bash
sudo apt install build-essential pkg-config git curl \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell-dev libgtk-3-bin \
  libasound2-dev libdbus-1-dev libssl-dev libxdo-dev libudev-dev libpipewire-0.3-dev \
  libx11-dev libxi-dev libxtst-dev libxkbcommon-dev libwayland-dev \
  clang cmake ninja-build dbus python3-numpy strace squashfs-tools fuse3
```

**Debian 12**: the same names, and `libclang-dev`. `scripts/release/linux-deps.sh` is what the release build uses; it
changes the system it runs on, so give it a container.

**Fedora and Arch**: nobody has written down a list that was tried. Look for the packages with the same libraries. If you
get it to build, a pull request with the list is welcome.

**Windows and macOS**: nobody has built or started this version there; its code has only passed a type check.
`.github/workflows/ci.yml` is written to build it on GitHub's own `windows-2025` and `macos-15` machines and installs
nothing there but Rust, Node and pnpm. You also need CMake and the C++ tools of Visual Studio or Xcode, which those machines
come with. Nobody has written down what a fresh computer needs.

## First build

```bash
git clone https://github.com/infiniV/VoiceFlow.git
cd VoiceFlow
pnpm -C app install
pnpm -C app tauri dev
```

The first build can take many minutes, because it also compiles the speech engine. Then VoiceFlow Dev opens, and a change in
`app/src/` shows at once.

Two parts are off in a plain build, because they need more from your system. Add them with `--features`:

- `layer-shell`: the pill at the edge of the screen on Linux. Needs `libgtk-layer-shell-dev`.
- `vulkan`: speech on the graphics chip on Linux and Windows. Needs the Vulkan headers and `glslc`. Those of Debian 12 are
  too old.

```bash
pnpm -C app tauri dev --features layer-shell
```

## Checks

```bash
scripts/check.sh --fast    # while you work: formatting, lints, the tests of what you changed
scripts/check.sh           # before a pull request: everything CI runs
```

On Linux both look at the pill in a headless Chromium. They take one from your `PATH`, or the one in `VF_CHROMIUM`:

```bash
export VF_CHROMIUM=$(scripts/ci/fetch-chromium.sh ~/.cache/voiceflow-chromium)
```

`scripts/agent-e2e.sh` runs the whole app, from a voice in a file to the text, with no window and no sound. It needs Linux
and 340 MB of test models:

```bash
scripts/ci/fetch-test-models.sh
scripts/agent-e2e.sh
```

`scripts/vf-agent` drives one such app step by step. `.claude/skills/verify-voiceflow/SKILL.md` explains it, with a recipe
for each feature.

`scripts/ci/cross-check.sh` type-checks the Windows and macOS code on Linux, after
`rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin`. It links and runs nothing.

If you change a command or a type the pages use, run `cargo test -p voiceflow --lib export_bindings`. It writes
`app/src/lib/bindings.ts`. Do not edit that file by hand.

If you change what the README's pictures show, run `scripts/screenshots.mjs` and look at them. It takes them from the app on
made-up data.

**Some things no script can check**: a real microphone, a real paste, the pill on a real screen, another desktop.
[docs/v2/LAPTOP-CHECKS.md](docs/v2/LAPTOP-CHECKS.md) lists them with the steps. Most have never been done. Doing one on your
system and writing down what happened helps as much as code.

## Rules the checks know

[AGENTS.md](AGENTS.md) has the table of checks and what each one caught. The ones you will meet first:

- No `unwrap()` in the app's own code, and no `#[allow]` without a reason.
- Every request goes through `vf-net`, so that "Stay offline" stops it.
- Files of the user are deleted only through `remove_inside`.
- Pages use words, not icons.
- A bug you fix gets a check that would have found it, in the same change.

## Commits and pull requests

- Commits: `type(scope): what is different now`, for example `fix(hotkeys): the modifier count is read on Linux only`. Types
  in use: `feat`, `fix`, `test`, `docs`, `chore`. The scope can be left out.
- Pull requests go to `main`. Say why, what changed, and how you checked it. Say plainly what you could not check.
- Never put a real dictation, a name or a key into a test, a picture or an issue.

A report of a bug or an idea is an [issue](https://github.com/infiniV/VoiceFlow/issues). For a bug, add the text of "Save a
report…" from Settings, "This computer".

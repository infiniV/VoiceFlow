# Agents working on VoiceFlow v2

- **Gates:** `scripts/check.sh` is what CI runs on all three OSes; run it before you hand work back. `scripts/check.sh --fast` is the inner loop (about 7-15 s warm): fmt, repo rules, clippy, tests of the crates you changed (against `origin/v2`, or `CHECK_BASE`), bindings export if Rust changed, frontend typecheck + ESLint + vitest. Full adds every test, the `e2e` feature (Linux), and `vite build`. CI runs its three lanes beside each other on Linux and Windows, and in one job on macOS, where runners are scarce: `scripts/check.sh text`, `clippy`, `test`.
- **Live proof, headless:** `scripts/agent-e2e.sh` builds the `e2e` binary, runs dictation → learning → dictation → meeting → transcribe on a throwaway data dir, prints PASS/FAIL lines and exits 0 only on pass. Its parts are the files in `scripts/e2e/`; `scripts/agent-e2e.sh worker` runs one of them, with an instance of its own. Nothing appears on screen or plays through the speakers.
- **Driving one feature:** read `.claude/skills/verify-voiceflow/SKILL.md` (Launch, Doctor, Drive, Evidence, Cleanup, Known failure modes) and the recipe in `.claude/skills/verify-voiceflow/features/`. The harness is `scripts/vf-agent`.
- **Hard rules:** no visible window, tray icon, focus or cursor change, keystrokes into real windows, `pw-play` or reads of the operator's clipboard. Kill only PIDs you started, never by name. Never touch `~/.VoiceFlow`, the real keyring or the default data dir.
- **Every bug or mistake you hit adds a check** to `scripts/agent-e2e.sh`, `scripts/vf-agent doctor`, or the skill's Known failure modes, in the same change.
- Decisions and evidence: `docs/v2/LOG.md`; how it is put together: `docs/architecture.md`; what each page is: `docs/README.md`; bindings `app/src/lib/bindings.ts` are generated (`cargo test -p voiceflow export_bindings`), never hand-edited.

## Profiles

A build is "VoiceFlow Dev" unless it was built with `VOICEFLOW_CHANNEL=release`. Dev has its own data folder, ids, keys and tray colour and never starts at login; with `VOICEFLOW_DATA_DIR` any build is a test build in that folder. The table is in `docs/architecture.md`, the code in `crates/vf-core/src/profile.rs`.

To run a checkout as the real app on purpose, on the user's own history and keys. Only the user does this, after making a copy (`docs/v2/LAPTOP-CHECKS.md`, first U6 row, which also says what `$T` is):

```bash
pnpm -C app install && pnpm -C app build && VOICEFLOW_CHANNEL=release CARGO_TARGET_DIR="$T" cargo build -p voiceflow --features custom-protocol,layer-shell,vulkan
```

## Checks

Each gate exists because an agent made the mistake once.

| Gate | Catches | Lives in |
|---|---|---|
| `[workspace.lints]` | `dbg!`, `todo!()`, `println!`/`eprintln!` outside tests (binaries and examples opt out at the top of the file with a reason), `#[allow(...)]` without `reason = "..."` | `Cargo.toml`, `clippy.toml` |
| unwrap/expect deny | `unwrap()`/`expect()` in app runtime code; a proven invariant gets `#[allow(clippy::unwrap_used, reason = "...")]` | `app/src-tauri/src/lib.rs` |
| repo rules | a crate without `[lints] workspace = true`, two examples/bins with one name, a golden file no test names, filler data (`lorem`, `John Doe`, ...) in `app/src`, `TODO`/`FIXME` markers | `scripts/lint-repo.mjs` |
| ESLint | `console.log`, `debugger`, `@tauri-apps/api` imports outside `src/lib`, `src/mock`, tests, `lucide-react` anywhere (actions are words) | `app/eslint.config.js` |
| docs | a command, path, option, setting or variable in a page that does not exist, a dead link, a feature 2.0 took out, a claim to be the best, a download of 2.0 before there is one, words in quotes the app never says | `scripts/lint-docs.mjs`; the rules are at its top |
| README pictures (by hand, needs a Chromium) | a picture of an old page, or one with real words in it | `scripts/screenshots.mjs`, then look at them |
| profile rules | an app id, data folder or keyring name spelled out in code, a file deleted without `remove_inside` | `scripts/lint-repo.mjs` |
| two builds side by side (Linux) | a dev build that shares a file, id, key or autostart entry with a release build | `scripts/ci/check-isolation.sh`, run by `agent-e2e.sh` |
| macOS and Windows config | a missing permission text, entitlement or C++ runtime, a minimum macOS too old for recording a meeting, a new cpal nobody checked for it | `scripts/lint-repo.mjs` rule 11 |
| live desktops (CI, by hand or weekly) | on a real macOS and Windows: a key not heard, a paste that does not land, a pill that is missing, in the wrong place, not see-through or in the way | `.github/workflows/live-desktop.yml`, `scripts/ci/live-*`, `scripts/ci/pill_picture.py` |
| C++ runtime (release) | an installer without a runtime library that a program in it loads | `scripts/release/runtime-dlls.py` |
| live words (Linux) | no words in the pill before the release, a text that is not the same without them, a release that waits for a look, words of a cancelled take on the disk | `words.*` in `scripts/agent-e2e.sh`, `scripts/e2e-privacy.sh`, `crates/vf-stt/tests/supervisor.rs` |
| one network client | a request that does not go through `vf-net`, so that "Stay offline" would miss it; a page that loads or sends something itself, a CSP that allows another host | `scripts/lint-repo.mjs` |
| privacy (Linux, needs strace) | a connection while "Stay offline" is on, dictated words in a log, crash file or report, a file or key that "Erase everything" leaves, a linked file outside that it deletes | `scripts/e2e-privacy.sh`, run by `agent-e2e.sh` |
| updates (Linux x86_64, needs FUSE) | a release that reaches more than its percentage or that a stop does not reach, a wrong signature, an old list, a cut-off download or a full disk that changes the program, a check, download or installation while somebody talks, a restart nobody asked for, a migration without its copy, a test build that looks for updates | `scripts/e2e-updates.sh`, run by `agent-e2e.sh`; `crates/vf-update/tests/` |
| no updater for package managers | `--no-default-features` that does not compile or still has `vf-update` in it | `scripts/ci/shipped-features.sh` |
| update key | the private half of a signing key in the repo | `scripts/lint-repo.mjs` |
| Promote | a release older than the one before, a skipped step, a list the app would refuse | `scripts/release/updater-manifest.mjs`, `test_release.py manifest` |
| damaged data (Linux) | a bad settings value or row, a newer or damaged database, a failed or killed migration, a read-only folder that stops the start or loses the rest | `scripts/e2e-data.sh`, run by `agent-e2e.sh` |
| release profile | a package or installer built without `VOICEFLOW_CHANNEL=release` | `scripts/release/is-release.sh` |
| pill check (Linux, needs a Chromium) | two pill states that look alike in greyscale, wrong or cut-off words, text under 4.5:1, a page loaded during a take that misses it, motion while hidden or with reduced motion, more than 30 frames a second, live words that are cut off, outlive their take or make the pill jump | `scripts/pill-check.mjs` |
| cue sounds (Linux, needs numpy) | a sound that `scripts/gen-cues.py` does not make byte for byte, or a file nobody made | `scripts/gen-cues.py --check` |
| setup pictures (by hand, needs a Chromium) | in any state of setup, light, dark or small: a missing light, sideways scrolling, a cut or wrapped button, words on the light | `scripts/setup-shots.mjs <dir>` |
| contrast test | text under 4.5:1 or a control edge under 3:1, light or dark, also over the aurora | `app/src/styles/contrast.test.ts` |
| bindings drift | hand-edited or stale `bindings.ts`, including commands the `e2e` feature would add | `scripts/check.sh` |
| package rules | a deb, rpm or AppImage with an undeclared library, a missing licence, a stray file, or too big; versions that disagree | `scripts/release/verify-linux.sh`, `preflight.sh`; `scripts/release/test_release.py` breaks stand-ins to prove both |
| workflow rules | actions not pinned by hash, a runner that costs money, build files kept longer than a week, a cached build that fits only one processor, a release that starts by itself, a pull request build that needs a secret, an end-to-end part that no job runs, a job that `result` does not wait for | `scripts/ci/lint-workflows.sh` |
| shipped features | `vulkan` or `layer-shell` code that no longer compiles | `scripts/ci/shipped-features.sh` |
| cross check (Linux, by hand) | Rust code or a warning that only a Windows or macOS build would show; it does not link or run anything | `scripts/ci/cross-check.sh` |
| hotkey protocol tests | one press reported twice, a chord bound by halves, a restarted compositor never asked again, a take ended by a key check that can't see the key | `crates/vf-input/src/{wl_hotkey/tests,desktop,watchdog}.rs` |
| drowned words | a few words with much quiet around them that come back empty, a second look that turns a click into a word, runs on after a cancel or past its time, or holds up the next take | `crates/vf-stt/src/worker.rs`, `crates/vf-stt/tests/supervisor.rs`, `takes.*drowned*` in `scripts/agent-e2e.sh`; rates with `bench/stt/quiet.py` |
| scripted speech worker | a take lost or delivered twice when the worker dies or hangs, a take that waits behind a file, a second model that is never freed | `crates/vf-stt/tests/supervisor.rs` |
| settings round trip | a new `Settings` field left at its default in `every_field_changed()` | `crates/vf-core/src/settings.rs` |

Local runs only see Linux `cfg` branches. Code under `#[cfg(target_os = "windows" | "macos")]` or `cfg_attr(not(target_os = "linux"), ...)` is first compiled by CI, or here by `scripts/ci/cross-check.sh`; keep those branches tiny, use every binding on every OS, and give their `allow`s a reason.

**Every new mistake gets a check** here (a lint, a repo rule, a test) or in `.claude/skills/verify-voiceflow/SKILL.md`, in the same change.

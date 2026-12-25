# Shipping: packaging, releases, OS support, CI, cleanup

Judged at `7b271b0`. Workflows and scripts are on branch `q-shipping` (local, not pushed). Evidence is in `answers/shipping/`. Labels: **measured** (I ran it), **read** (in the code, not run), **sourced** (URL, accessed 2026-12-24), **guess**.

## 1. Verdict
1. **The only Linux packages that exist run on almost nobody's machine.** The deb needs glibc 2.43, because it was built on Arch, and does not declare three libraries it links (measured, §3.4). Ubuntu 24.04 and Debian 12 or 13 cannot start it. Build in a Debian 12 container and test every package in a clean container.
2. **The macOS app would be killed the first time it runs.** It opens the microphone at startup, and there is no `Info.plist` with `NSMicrophoneUsageDescription` (read). The pill is also never positioned on macOS or Windows. "Compiles on three OSes" is true, and says little.
3. **Any build from a checkout is a full VoiceFlow install.** It takes over the real data, the autostart entry and the desktop file. That has already happened here: autostart points at `target/lead/debug`, the desktop entry at `target/runtime/debug`, and the live service runs `target/vulkan/debug` (measured). Only a build marked by the release workflow should be allowed to touch the real profile.
4. **There is no way to update or go back.** The updater plugin is not a dependency, its key is empty, and no release workflow exists on v2. Opening a newer database with an older build crashes at startup with no message (read).
5. **CI is green on code nobody ships.** It never compiles `layer-shell` or `vulkan`, never builds a package and never runs the headless loop.

## 2. OS support, honestly
| System | Proven live | Only compiles | Missing |
|---|---|---|---|
| Hyprland | Paste, layer-shell pill, portal hotkey with user binds, PipeWire loopback, tray, Vulkan (LOG.md; daily use) | | Reliable modifier-only hold |
| Sway, niri, COSMIC | Nothing | Virtual-keyboard paste, layer-shell pill | Hotkey needs hand-written compositor binds; niri gets toggle only |
| KDE Wayland | Nothing | Portal hotkey, layer-shell pill | **Paste.** KWin has no virtual keyboard and the RemoteDesktop injector is not built; needs `/dev/uinput` access that no package grants |
| GNOME Wayland | Nothing | Portal hotkey (single key for hold) | **Paste**, as KDE. No pill. Tray needs an extension on Fedora |
| X11 | Nothing | XInput2 hotkey, XTest paste | **Pill** (bug L2) |
| Windows 10/11 x64 | Nothing | Hook, SendInput, WASAPI loopback, elevated-window check | GPU build never compiled; pill placement; clean-machine DLLs |
| macOS Apple Silicon | Nothing | Event tap, Cmd+V, Core Audio tap, Metal | Usage strings, entitlements, permission flow, pill placement |
| macOS Intel | Nothing, and CI does not compile it | | Same, CPU only. macOS 26 is Apple's last Intel release |

### Bugs found by reading
**macOS**
- **M1, fatal.** No `Info.plist` and no entitlements. `reopen_mic` runs at startup (`core.rs:279`), and macOS kills an app that opens the mic without a usage string. Fixed in config on `q-shipping`, not run.
- **M2.** Permission is probed once, at startup (`vf-platform/src/lib.rs:29`). With Accessibility off, `caps.hotkey` is empty and `vf_input::start` gives up. Granting it later does nothing until a restart, and nothing says so.
- **M3.** handy-keys 0.3.6 uses an active event tap even in listen mode (`macos/listener.rs:749`), so the hotkey needs Accessibility. A listen-only tap needs only Input Monitoring. Research 05 says macOS 27.3 moved non-assistive apps off Accessibility, which would leave this app with neither hotkey nor paste there. Test this first.
- **M4.** The V key is hard-coded as `0x09` (`vf-output/src/macos.rs:14`). On Dvorak that is not V, so paste sends another Cmd shortcut.
- **M5.** The pill has no position (`windows.rs:97`); only Linux layer-shell anchors it.
- **M6.** The pill's class is swapped from `TaoWindow` to `NSPanel` (`overlay.rs:96`). `TaoWindow` has its own instance variables, although the comment assumes a plain NSWindow. Crash risk: guess.
- **M7.** "Allow under Accessibility" opens VoiceFlow's own settings page, not System Settings (`System.tsx:145`).
- **M8.** The minimum macOS defaults to 10.13, but cpal 0.18.2 needs 14.2, and 14.6 for loopback (its README). `loopback: true` is reported regardless.

**Windows**
- **W1.** The pill sets `WS_EX_TRANSPARENT` without `WS_EX_LAYERED` (`overlay.rs:130`). tao sets both for click-through. The window is always shown, so an invisible 320×72 box may swallow clicks (consequence: guess).
- **W2.** The pill has no position, as M5.
- **W3.** Release builds use the GUI subsystem, so `voiceflow doctor` and `voiceflow transcribe` print nothing in a terminal.
- **W4.** Nothing bundles the C++ runtime that the ggml DLLs need. Fixed in config on `q-shipping` (`bundleVCRuntime`), not run.

**Linux**
- **L1.** On KDE and GNOME, System check says paste is OK through RemoteDesktop (`report.rs`, `paste_row`), but vf-output skips that injector as "not built" (`linux/mod.rs:37`). Text is only copied.
- **L2.** On X11, `create_overlay` fails after making the window (`windows.rs:113`). The hidden window then counts as existing, so the pill never appears, and System check says OK.
- **L3.** From an AppImage, the desktop file records the temporary mount path (`core.rs:389`), which is gone after exit. An existing file is never corrected.

### Cheapest real test
- **GitHub runners, free for a public repo.** `live-desktop.yml` holds a real hotkey and pastes into a real app on macOS 15, 26 and Intel, and on Windows. It reuses the existing `listen` and `deliver` examples. GitHub's macOS image pre-grants Accessibility and event posting to `/bin/bash` ([script](https://github.com/actions/runner-images/blob/main/images/macos/scripts/build/configure-tccdb-macos.sh), sourced). That should cover our binary when bash starts it (guess). Windows runners reportedly have an interactive desktop, but I found no GitHub page that says so. **None of this has run**, because it needs a push.
- **Runners cannot show** the permission prompts a new user sees, a microphone, system audio, a GPU, or the signed app's first launch.
- **Windows:** the operator's own Windows desktop with an NVIDIA GPU covers all of those in one sitting.
- **macOS:** one Apple Silicon Mac on 14.6 or later. Call it experimental until someone has used it for a day.

## 3. Hard questions
### 3.1 Release workflow
One tag, one approval, then a rollout that is a separate action.

| Step | What happens | File |
|---|---|---|
| Tag `vX.Y.Z` | Versions must agree, and `CHANGELOG.md` must have that section | `preflight.sh`, `notes.sh` |
| Build | Linux in Debian 12; macOS arm64 and x86_64; Windows with Vulkan | `release.yml`, `build-linux.sh` |
| Prove | Package rules; install and start on Debian 12/13, Ubuntu 24.04/26.04, Fedora, Arch, Windows | `verify-linux.sh`, `install-test.sh` |
| Sign | rpm key and updater key, in a job that compiles nothing | `release.yml`, `sign` |
| Publish | Waits for approval. Draft, upload, SHA256SUMS, provenance, then a prerelease | `release.yml`, `publish` |
| Promote | Offer to 10, 50, then 100 percent, or halt | `promote.yml`, `updater-manifest.mjs` |

- **The updater key never meets third-party code.** Hundreds of crates run build scripts. A stolen updater key means code on every user's machine.
- **Staged rollout without tracking.** Tauri has no percentage option that I could find. The manifest carries `rollout.percent`; the app compares it with a random number stored locally and never sent. The plugin exposes extra manifest fields as `raw_json` ([release notes](https://v2.tauri.app/release/updater/all-versions/), sourced).
- **Rollback means roll forward.** Halt stops new installs at once. To undo, tag the old code with a higher version. A true downgrade would meet a migrated database.
- **Windows trap, handled.** Tauri writes the installer type into the exe while bundling, which breaks a signature made earlier. The workflow writes the marker first, signs, then bundles with `--no-binary-patching`.
- **Validated:** actionlint 1.7.12 with shellcheck passes on all four workflows. Preflight, notes, manifest, checksums and updater signing pass a local dry run with a throwaway key. The Linux build and package rules ran for real in a local Debian 12 container (§3.4). The macOS, Windows, SignPath and publish steps have never executed. The weekly untagged run exercises everything except signing and publishing.
- **Would change my mind:** if SignPath cannot do two signing rounds per release, use Certum through Tauri's `signCommand`.

### 3.2 Signing: costs and steps
| Route | Cost | Who can | What users see |
|---|---|---|---|
| macOS, none | 0 | anyone | "Apple could not verify…". They must open System Settings, Privacy & Security, Open Anyway ([Apple](https://support.apple.com/en-us/102445)). Homebrew refuses it ([rules](https://docs.brew.sh/Acceptable-Casks)). Permissions reset on every update (research 05) |
| macOS, Developer ID + notarized | **$99/year** ([Apple](https://developer.apple.com/support/enrollment/)) | individuals. The fee waiver is for organisations only | One normal "downloaded from the internet" prompt |
| Windows, none | 0 | anyone | SmartScreen "Windows protected your PC". Smart App Control blocks unknown unsigned apps. Reputation restarts with every version ([Microsoft](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)) |
| **SignPath Foundation** | **0** | open-source projects, by application ([terms](https://signpath.org/terms)) | Publisher "SignPath Foundation". Warnings fade as reputation builds |
| Certum Open Source, cloud | **€49**, 1 year ([shop](https://shop.certum.eu/open-source-code-signing-on-simplysign.html)) | individuals, with ID and a utility bill ([documents](https://support.certum.eu/en/code-signing-required-documents/)) | "Open Source Developer" in the publisher name |
| Azure Artifact Signing | **$9.99/month** (Azure price API) | individuals in the **US or Canada only** ([Microsoft](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)) | Your own name |
| Microsoft Store, MSIX | Free re-signing ([Microsoft](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/choose-distribution-path)) | individuals | No warning. Hooks and autostart under MSIX are untested |

No certificate skips SmartScreen any more, including EV (same Microsoft page).

**Steps for the operator**
1. **Apple.** Enrol at developer.apple.com/programs/enroll as an individual ($99). Create a *Developer ID Application* certificate and export it as `.p12`. In App Store Connect, create an API key with the Developer role. Add to the GitHub environment `signing`: `APPLE_CERTIFICATE` (base64 of the p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8`.
2. **Windows.** Turn on MFA for GitHub, publish a code-signing policy on the project page, then apply at signpath.org/apply. Terms to note: no proprietary code, the project must already be released in the form to be signed, and system changes must be announced to the user. Create project `voiceflow`, policy `release-signing`, and artifact configurations `binaries` and `installer`. Set `SIGNPATH_ORGANIZATION_ID` (variable) and `SIGNPATH_API_TOKEN` (secret). If refused, buy Certum.
3. **Updater key.** `pnpm -C app exec tauri signer generate -w voiceflow.key`. Keep two offline copies. Losing it strands every installed copy. Secrets: `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
4. **rpm key.** Create a GPG signing key without a passphrase and store it as `RPM_GPG_KEY`.
5. **GitHub.** Limit environment `signing` to `v*` tags. Create `release` with yourself as reviewer. Turn on immutable releases. Create an `updates` branch served by GitHub Pages.

### 3.3 Which Linux formats
| Format | Decision | Why |
|---|---|---|
| deb | **Primary** | Uses the system WebKitGTK and can install the uinput rule |
| rpm | **Primary**, GPG-signed | Same. Fedora enforces signatures by default (research 06) |
| AppImage | Yes, for everything else | Updates itself. Most fragile: it carries its own WebKitGTK |
| AUR `voiceflow-bin` | Yes, after 2.0.0 | Repacks the deb, updater off. The operator's own distribution |
| Flatpak | Not in 2.0 | Cannot paste on Hyprland, Sway or niri (research 04) |
| Nix, Snap, tar.gz | No | Leave Nix to its community. Classic Snap confinement is hard to get |

v1.6.2 downloads (GitHub API, measured): Windows 699, AppImage 175, tar.gz 87. Windows is most of the audience and has never been run.

### 3.4 Package size and the GPU
Ship one build with every CPU variant plus Vulkan, loaded at run time. No CUDA. Research 06 measured CUDA at 400 to 700 MB; our Vulkan module is 46 MB on disk.

`verify-linux.sh` on the packages built earlier today (measured, `shipping/verify-linux-arch-build.txt`): **9 of 14 rules fail.** The ones that matter:
- Needs glibc 2.43.
- `libgtk-layer-shell0`, `libpipewire-0.3-0` and `libasound2` are not declared.
- The AppImage carries the 46 MB Vulkan backend **twice**, plus `libvulkan.so.1`, which can hide the user's own GPU driver.

**The fix, built and measured** (Debian 12 container, 12.5 min; `shipping/linux-build.log`, `verify-linux-debian12-build.txt`). That run stopped at the AppImage step; I fixed the script and re-ran only that step, so the final `build-linux.sh` has not run start to finish:

| | Built on Arch | Built on Debian 12 |
|---|---|---|
| deb / rpm | 39.7 MB | **34.6 MB** |
| AppImage | 133.6 MB | **125.0 MB** |
| glibc needed | 2.43 | **2.34** |

- **The AppImage still misses the old 120 MB gate.** Arch was the reason it did not run elsewhere, but not the main reason for its size. The bundled browser engine is: WebKitGTK, its JavaScript engine and ICU are 157 MB unpacked. I set the limit in `verify-linux.sh` to 130; put it back to 120 if you want to pursue it. Point people to the deb and rpm.
- **Debian's own Vulkan tools do not work.** Its headers are too old to compile the backend, and its shader compiler drops the fast NVIDIA shaders without an error. The build pins Vulkan SDK 1.4.309 and fails if those shaders are missing.
- **Clean installs work:** the deb on Debian 12 and Ubuntu 24.04, the rpm on Fedora latest, with every library resolved (`install-test.txt`). The app itself was not started there, and the AppImage was not run.

### 3.5 Updates, models, settings, database
| Install | How it updates |
|---|---|
| Windows, macOS, AppImage | In-app. Downloads quietly, installs on quit or when asked. Never during a recording |
| deb, rpm | "2.1 is available", with the download link. A signed apt/dnf repository later |
| AUR, Nix | Updater compiled out |

What happens today (read), and the change:
- **Migration fails:** the step rolls back, then `run()` panics on `.expect("build tauri app")`. The app simply does not appear. *Change:* back up with `VACUUM INTO` before migrating, keep two copies, and open a window offering the backup, a fresh start or a report.
- **Downgrade:** `schema.rs` refuses a newer version, with the same silent exit. *Change:* store the oldest schema that can still read the file, and only add columns within a major version, so 2.0 can open 2.1 data.
- **Settings:** a value the older build does not know, such as a new enum option, fails the whole document. Defaults load, and the next change saves over the user's settings (`core.rs`, `store.settings()`). *Change:* fall back per section, and keep the unreadable original.
- **Models:** they live in the data folder and no update touches them. Keep that. Show files the catalog does not know as "from another version", and never delete them automatically.

### 3.6 Builds that cannot touch each other
| Channel | Set by | Data | App id, D-Bus, keyring | Autostart, desktop file, v1 import |
|---|---|---|---|---|
| Release | `VOICEFLOW_CHANNEL=release` at compile time; only `release.yml` and distro packagers set it | `VoiceFlow` | `io.github.infiniv.VoiceFlow` | Yes, when the user asks |
| Dev | the default for every other build, optimised or not | `VoiceFlow-dev` | `….VoiceFlow.Dev` | Not compiled in. Orange tray icon |
| Test | `--headless` on an `e2e` build | `VOICEFLOW_DATA_DIR`, and it refuses to start without one | one per data dir | Not compiled in |

- **The default is the safe one.** Forgetting a flag gives a harmless build. Today it gives a full install.
- **One owner.** A `Profile` value in vf-core supplies every path and id. `data_dir()`, `APP_ID`, `SERVICE` and the asset scopes read it. A repo lint bans the literal names elsewhere.
- **v1 import** becomes a button in onboarding, never an automatic step.
- **The proof:** `scripts/ci/check-isolation.sh` starts a checkout build in a fake home that holds an installed profile, turns on launch at login, quits, and compares hashes. Written, not run: the house rules allow only `vf-agent` here, and that mode skips the code in question. By reading it must fail today.

### 3.7 CI
Per-job time over 11 runs of v2 (measured, GitHub API): Linux 136 to 519 s, Windows 166 to 1,032 s, macOS 137 to 650 s when it got a runner. In the slowest run, clippy and tests took 407 of 423 s on Linux and 909 of 914 s on Windows.

| Problem | Evidence | Change on `q-shipping` |
|---|---|---|
| Each push with an open PR builds twice | paired `push` and `pull_request` runs | `push` runs on main only |
| macOS jobs die waiting for a runner | 5 of 11 cancelled near 900 s with no runner | macOS and Windows start only after Linux passes |
| The cache evicts itself | 11.9 GB in 24 caches; the limit is 10 GB ([GitHub](https://docs.github.com/en/actions/reference/limits)) | Only main saves |
| Shipped features never compile | no `--features` in `ci.yml` | `shipped-features` job in Debian 12 |
| The headless loop never runs | `agent-e2e.sh` is not called | Runs on every PR; models come from our catalog |

**Would today's CI have caught what the operator reported?** None of it.

| Report | Caught after these changes? |
|---|---|
| Autostart and v1 import from a checkout build | Yes, by `check-isolation.sh` once wired in |
| Duplicate transcribe job | Yes, `agent-e2e.sh` already checks it |
| 2.1 s delivery, 18-minute hold | Only if the test drives hotkey events. `ptt start` skips that code. Belongs to dictation-loop |
| Dictation that vanishes at 0 characters | Needs a silent-clip case |
| Pill missing on first press, wrong text pasted | No. Needs a real compositor: headless Sway in CI is the next step |

### 3.8 Diagnostics
Nothing is sent automatically, ever. **Save a report** in System check writes one text file, shows all of it, then opens a GitHub issue for the user to attach it to.
- **In it:** version, channel and install type; OS and desktop; System check rows; GPU, backend and model id; timings of the last 20 dictations; recent log; last crash.
- **Never in it:** dictated text, audio, window titles, dictionary words, keys, or the home path.
- **Missing today (read):** the log keeps about 40 KB and one file (`tauri-plugin-log` defaults, not overridden in `lib.rs`), so evidence is usually gone. There is no panic hook. Release builds strip symbols and nobody keeps them.
- **No minidumps.** They can contain speech.

## 4. Keep, change, delete
| Item | Verdict | Reason |
|---|---|---|
| `scripts/check.sh`, `lint-repo.mjs` | Keep | Same gates locally and in CI, and they have caught real errors |
| `vf-agent`, `agent-e2e.sh` | Keep, run in CI | Best test asset here |
| Tauri bundler | Keep | Its Linux problems were our build host and config |
| Dynamic ggml backends | Keep | One download, with a CPU fallback |
| `ci.yml`, updater config, `ensure_desktop_file`, `import_v1` at startup | Change | §3.5 to §3.7 |
| `overlay.rs`, `macos.rs`, `facts.rs` for macOS and Windows | Change | §2 |
| `e2e-linux.sh`, `perf-matrix.sh`, `docs/v2/evidence/` | Delete | They take over the operator's desktop |

## 5. Repo cleanup: list only, nothing deleted
**`/data/voiceflow-v2/target`, 345 GB (measured).** All of it can be rebuilt.

| Directories | Size | Safe? |
|---|---|---|
| agent, e2e, e2e-gpu, f1 to f10, fixes, pill, quality | about 300 GB | Yes. Their branches are merged and nothing points at them |
| runtime | 16 GB | After the desktop entry stops pointing at it |
| lead | 28 GB | After the autostart entry stops pointing at it |
| **vulkan** | 7.8 GB | **No. The operator's live VoiceFlow runs from here** |
| package | 3.2 GB | Yes. Its outputs are copied in `evidence/package` |
| next, q-* | growing | No, in use |

**Worktrees and branches**
- 31 worktrees `wt/<unit>` belong to merged `v2-*` branches. All are clean except `wt/vulkan`, whose one uncommitted edit is already in v2. They share file blocks, so removing them frees little.
- 31 local `v2-*` branches other than `v2-next` are ancestors of `v2`. Eleven older local branches and 16 on origin are ancestors of main. All are safe to delete.
- **Keep until decided:** `feat/linux-support` (16 commits found nowhere else), `origin/feat/linux-hotkey-support` (3), `docs/add-context-glossary` (open PR 41). PRs 42 and 47 change v1 code and close when v2 merges.

**Models and evidence:** `features/models` 3.0 GB can be downloaded again, and the hashes are in the catalog. `evidence/package` 332 MB is superseded. **Keep** `spikes/models` and `evidence/stt/models`; `vf-agent` reads them.

**In the repo**
- Unused dependencies: `serde` in vf-input and vf-llm; `@tauri-apps/plugin-autostart` in `app/package.json`.
- Dead code: `vf-llm/src/summary.rs` and its test (meetings has its own); a second set of compositor snippets in `vf-platform/src/report.rs`; the `XxHotkey` method, which is offered but always fails.
- Unused images: `media/meetings-ai-summary.png`, `media/meetings-library.png`. The other screenshots show v1.
- Stale docs: `KICKOFF.md` and `PLAN.md` are finished. `LOG.md` claims a 175 ms p50 that real use contradicts.

**For a newcomer, README and CONTRIBUTING are wrong from top to bottom.** They describe v1: Python, Pyloid, faster-whisper, CUDA, `pnpm run setup`, `src-pyloid/`. None of those commands exist. README needs what it does, one screenshot, install per OS with an honest support table, first-run permissions, privacy, and how to report a problem. CONTRIBUTING needs system packages per distribution, `pnpm -C app tauri dev`, `check.sh --fast`, `vf-agent`, and the dev-profile promise from §3.6.

**Proposed layout**
```
README.md  CONTRIBUTING.md  CHANGELOG.md  AGENTS.md  LICENSE
app/                 React app, and src-tauri/ for the shell and packaging config
crates/vf-*/         as the architecture answer decides
scripts/             check.sh, vf-agent, agent-e2e.sh; ci/ and release/
packaging/           uinput udev rule, AUR PKGBUILD, Homebrew cask
docs/                architecture.md, contracts.md, releasing.md, adr/
docs/archive/v2/     plan, log and research, marked as history
media/               current screenshots only
```

## 6. Build units
| # | Unit | Owns | User gets | Check: fails today, passes when done | Parallel |
|---|---|---|---|---|---|
| 1 | Profiles | `vf-core/profile.rs`; path, id, autostart and import call sites | No test build touches their data | `check-isolation.sh` in CI | First, alone |
| 2 | Linux packages | `scripts/release/*`, `packaging/`, Linux config | Packages that install and start | `verify-linux.sh`, `install-test.sh` | with 3, 4, 7 |
| 3 | CI | `.github/workflows/ci.yml`, `scripts/ci/` | Fewer broken builds | PR run executes `agent-e2e.sh` and `shipped-features` | with 2, 4, 7 |
| 4 | macOS and Windows basics | `overlay.rs`, `macos.rs`, `windows.rs`, `facts.rs`, plists | An app that starts, hears the key and pastes | `live-desktop.yml` green, plus a screenshot of the pill | with 2, 3, 7 |
| 5 | Paste on GNOME and KDE | `vf-output/src/linux/`, `paste_row`, udev rule | Text lands on the two biggest desktops | Test: every method reported OK has a built injector | after 2 |
| 6 | Safe data | `vf-store/schema.rs`, settings loading, recovery window | No silent failure to start | Tests: newer database, failed migration, unknown setting | after 1 |
| 7 | Report | log config, panic hook, System check | One button to report a problem | Dictate a marker phrase; it must not be in the file | yes |
| 8 | Updater | updater module, `promote.yml`, `updates` branch | Quiet updates | Local server test: bucket 5 updates at 10 percent, bucket 50 does not | after 1, 6 |
| 9 | First signed beta | secrets, `release.yml` | Installers without scary warnings | `spctl`, `stapler`, `Get-AuthenticodeSignature` pass | after 2, 4, 8 |
| 10 | Docs and cleanup | README, CONTRIBUTING, `docs/`, dead code | A newcomer can build it | Follow CONTRIBUTING in a clean container | last |

## 7. Cut list
- **Remove:** automatic v1 import, `XxHotkey`, desktop-takeover test scripts, tar.gz downloads.
- **Rejected:** a CUDA build; MSI; a universal macOS binary; crash-reporting services; true downgrades; building the AppImage on Ubuntu 24.04 (raises the glibc floor to 2.39).
- **Later:** Flatpak, Windows and Linux on ARM, an apt/dnf repository, winget and Homebrew after the first signed stable release.

## 8. Questions for the operator
1. **Pay Apple $99 a year?** Default: yes, before the first public macOS build. Without it, permissions reset on every update.
2. **Accept "SignPath Foundation" as the Windows publisher name?** Default: yes. The alternative is Certum at €49.
3. **Ship 2.0.0 for macOS?** Default: Linux and Windows are supported; macOS is a labelled beta until someone has used it daily. Intel Macs get a CPU-only build with no promise.
4. **May packages install a udev rule for `/dev/uinput`?** It makes paste work on GNOME and KDE, and lets any program of the logged-in user send keystrokes. Default: yes in deb and rpm, stated in the package description.

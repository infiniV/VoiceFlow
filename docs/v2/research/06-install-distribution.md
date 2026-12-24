# 06 — Installation, packaging, distribution, updates, first-run model download

Research worker 6 of 7. Date: 2026-12-24. Scope: how VoiceFlow v2.0.0 gets onto Linux, macOS and Windows machines, how it
updates, how it gets GPU acceleration without a giant download, and how the first model arrives.
Every external claim has a URL and a date: the page's own date where it shows one, otherwise "acc. 2026-12-24" (the access date).
Numbers marked **measured** came from `gh api` or `curl` today. Statements marked *inference* are my reasoning, not a source.

---

## 0. Recommendations at a glance

| Area | v2.0.0 recommendation |
|---|---|
| Framework fit | Tauri 2.x stable (not the 3.0 alpha). Its bundler and updater cover every format below. Electron is the fallback (section 4). |
| Linux | **.deb + signed .rpm + AppImage (static runtime)**, x86_64 only. Publish an AUR `-bin` PKGBUILD. Defer Flatpak to 2.1+ and skip Snap. |
| macOS | **Two DMGs: arm64 (Metal) + x86_64 (CPU)**, Developer ID signed and notarized in CI. Own Homebrew tap first, then homebrew/cask. |
| Windows | **NSIS per-user `-setup.exe` (x64)** with the WebView2 `downloadBootstrapper`. Signed. winget manifest at launch. Skip MSI and MSIX for 2.0.0. |
| Updates | `tauri-plugin-updater` ≥ 2.10 with minisign keys and a static `latest.json` on GitHub Releases. Self-update for AppImage, NSIS and macOS. deb/rpm get a prompt (or pkexec install). Off for AUR/Nix. |
| GPU | One build per OS/arch. ggml with **dynamic backends: CPU variants + Vulkan** on Win/Linux x64, Metal on Apple Silicon, CPU-only on Intel Mac. No bundled CUDA. An optional CUDA pack can come post-2.0 only if benchmarks justify it. |
| Models | Download on first run from pinned Hugging Face commits, with SHA-256 checks, HTTP Range resume, a GitHub-Releases mirror and an "import file" offline path. Store in the per-OS local data dir. |
| v1 → v2 | One-time importer from `~/.VoiceFlow/` (DB, recordings, secrets). The Windows NSIS hook removes the Inno Setup v1 install. Offer to delete the v1 faster-whisper cache (it is the wrong format for ggml). |

---

## 1. Baseline evidence

**v1 (measured, `gh api repos/infiniV/VoiceFlow/releases`)**, v1.6.2 published 2026-06-11:
- `VoiceFlow-1.6.2-x86_64.AppImage`: 868 MB, 175 downloads.
- `VoiceFlow-1.6.2-linux-x86_64.tar.gz`: 925 MB, 87 downloads.
- `VoiceFlowSetup-1.6.2.exe`: 146 MB, 690 downloads.
- There is no macOS asset. `release.yml` builds Linux and Windows only, and the macOS DMG is built by hand per `docs/plans/release-guide.md`.

The v1 Linux job also needed three hand-written repairs, all in `/home/infiniv/Work/Project/VoiceFlow/.github/workflows/release.yml`:
- delete the bundled libasound/libportaudio because of distro-specific ALSA plugin paths;
- run `execstack -c` because kernel 6.8+ rejects RWE stacks;
- a `ldd` smoke test.

This is the "heavy and fragile" problem v2 must remove.

**Handy v0.10.3 (measured, `gh api repos/cjpais/Handy/releases/latest`, published 2026-12-07).** Handy is a Tauri 2 app with the same product shape.

| Asset | Size | Downloads* |
|---|---|---|
| `Handy_0.10.3_x64-setup.exe` (NSIS) | 16.4 MB | 64,096 |
| `Handy_0.10.3_x64_en-US.msi` | 31.4 MB | 5,563 |
| `Handy_0.10.3_arm64-setup.exe` | 10.6 MB | 2,412 |
| `Handy_0.10.3_aarch64.dmg` | 14.6 MB | 79,397 |
| `Handy_0.10.3_x64.dmg` | 14.8 MB | 6,387 |
| `Handy_0.10.3_amd64.deb` | 33.3 MB | 9,709 |
| `Handy_0.10.3_amd64.AppImage` | 107.9 MB | 6,283 |
| `Handy-0.10.3-1.x86_64.rpm` (uncompressed rpm, `compression: none`) | 88.0 MB | 1,714 |
| aarch64 Linux AppImage / deb / rpm | 105 / 29 / 74 MB | 499 / 398 / 614 |
| `latest.json` | <1 KB | 636,767 |

\*Counts include in-app updater downloads, because `latest.json` points at the setup.exe, deb, rpm and AppImage directly. Read them as relative demand only.

Other Handy facts that bear on v2:
- Its Linux x64 and Windows x64 builds use `transcribe-cpp` (ggml) with the `dynamic-backends` + `vulkan` features. Apple Silicon uses `metal`. Intel Mac and Windows-ARM are static CPU-only. Source: [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml) (acc. 2026-12-24).
- The Windows x64 NSIS installer with CPU variants + Vulkan is 16.4 MB. *Inference:* a VoiceFlow v2 on the same stack should land at roughly 15–35 MB per installer and about 100 MB for the AppImage, against v1's 146–925 MB.
- Handy's release CI is a 7-job matrix. **Measured** on run 47853391996, each job took 17–24 min, all running in parallel without the Rust cache ([release.yml](https://github.com/cjpais/Handy/blob/main/.github/workflows/release.yml), [build.yml](https://github.com/cjpais/Handy/blob/main/.github/workflows/build.yml), acc. 2026-12-24).

---

## 2. Linux

### 2.1 What each distro family expects (2026)

| Distro | Native expectation | Notes |
|---|---|---|
| Ubuntu 24.04 / 26.04, Debian 12/13 | `.deb`; App Center is Snap-centric; Flathub is opt-in | `libwebkit2gtk-4.1-0` is in Ubuntu 26.04 at 2.52.6 ([USN-8703-1](https://ubuntu.com/security/notices/USN-8703-1), acc. 2026-12-24; [packages.ubuntu.com resolute](https://packages.ubuntu.com/resolute/libwebkit2gtk-4.1-0)). FUSE2 is not installed by default: Launchpad #2139352 "seed libfuse2?" was closed Won't Fix/duplicate ([Jan 2026](https://lists.snapcraft.io/archives/foundations-bugs/2026-January/545304.html)). |
| Fedora 44/45, openSUSE | `.rpm` (must be **signed**) or Flathub | Fedora's "Enforcing signature checking by default" makes `rpm` refuse unsigned packages ([Fedora wiki](https://www.fedoraproject.org/wiki/Changes/Enforcing_signature_checking_by_default), acc. 2026-12-24). Handy hit this on Fedora 45 ([Handy #2622](https://github.com/cjpais/Handy/issues/2622), 2026-12-05). The RPM 6 upstream change makes SUSE likely too (same issue). |
| Arch / CachyOS / Manjaro | AUR (`-bin` repack of the deb/AppImage) | Handy has `handy-bin` (15 votes) and `handy` (source) on AUR (**measured** via AUR RPC). |
| NixOS | nixpkgs or a flake | Handy keeps a `nix-check.yml` CI job and disables its updater for Nix ([Handy #2115](https://github.com/cjpais/Handy/issues/2115), 2026-09-19). |
| Atomic (Bazzite, Silverblue) | Flatpak; AppImage as fallback | They cannot layer ydotool and similar tools easily ([Handy #1555](https://github.com/cjpais/Handy/issues/1555), 2026-06-29). |

*Inference from the Handy counts and v1 counts:* on Linux, `.deb` is in most demand, then AppImage, then rpm. v1's own AppImage beat its tarball 2:1. Drop the tarball.

### 2.2 Format-by-format

**AppImage**
- *FUSE.* Old-runtime AppImages need `libfuse.so.2`, which Ubuntu 24.04+ no longer ships by default (package renamed `libfuse2t64`) ([freedom-browser #564](https://github.com/solardev-xyz/freedom-browser/issues/564), 2026). The current `AppImage/type2-runtime` README says: "Since the runtime is linked statically, libfuse2 is no longer required on the target system" ([type2-runtime](https://github.com/AppImage/type2-runtime), acc. 2026-12-24). Releases: `20251108` (2025-12-08) and `continuous` (2026-10-19) (**measured**). Projects pin it via `appimagetool --runtime-file` ([strikehub PR #112](https://github.com/Strike48-public/strikehub/pull/112), 2026). The kernel FUSE module plus `fusermount3` are still used; `APPIMAGE_EXTRACT_AND_RUN=1` is the no-FUSE escape hatch.
- *Tauri's AppImage path* uses linuxdeploy. The Tauri docs do not mention FUSE or the static runtime ([Tauri AppImage docs](https://v2.tauri.app/distribute/appimage/), updated 2026-05-17). Plan a post-step: extract the AppDir and repack with `appimagetool --runtime-file <static runtime>` ([KDE bug 500889](https://bugs.kde.org/show_bug.cgi?id=500889) describes the same approach, acc. 2026-12-24).
- *WebKitGTK bundling breaks.* Reports so far:
  - Blank window or `EGL_BAD_PARAMETER` on Wayland with Mesa 26, caused by the bundled `libwayland-client` and GStreamer ([Stirling-PDF #6878](https://github.com/Stirling-Tools/Stirling-PDF/issues/6878), [llm_wiki #457](https://github.com/nashsu/llm_wiki/issues/457), 2026).
  - The linuxdeploy GTK hook forces `GDK_BACKEND=x11` ([dev.to write-up](https://dev.to/fengzeng/fixing-wayland-crashes-in-tauri-appimage-linuxdeploy-gtk-issue-1381), acc. 2026-12-24).
  - GTK init fails on Niri/NixOS ([Handy #2034](https://github.com/cjpais/Handy/issues/2034), 2026-09-04).
  - A bundled `libvulkan.so.1` (loader 1.3.290) silently disables GPU on distros with newer ICDs. Handy fixed it by excluding `libvulkan.so*;libwayland-client.so*` via `LINUXDEPLOY_EXCLUDED_LIBRARIES` ([Handy #1852](https://github.com/cjpais/Handy/issues/1852), 2026-08-04).
  - A community PR claims tauri-bundler 2.10 / CLI 2.12 ships a newer linuxdeploy GTK hook that fixes the Mesa issue ([omanote PR #15](https://github.com/TinyWorkshopDesign/omanote/pull/15)). I could not confirm this in Tauri release notes. Current stable is tauri-cli 2.13.1 / bundler 2.11.1, released 2026-12-12 (**measured**).
- *glibc.* Build on the oldest base that still has WebKitGTK 4.1 (Ubuntu 22.04 / Debian 12). A newer build host raises the glibc floor ([Tauri AppImage docs](https://v2.tauri.app/distribute/appimage/), 2026-05-17).
- *Size.* Tauri says AppImages grow from 2–6 MB to 70+ MB ([same](https://v2.tauri.app/distribute/appimage/)). Handy's is 108 MB with `bundleMediaFramework`.
- *Verdict:* ship it as the "any distro" format, with these rules:
  - use the static runtime;
  - exclude `libvulkan`, `libwayland-client`, `libwayland-egl` and `libwayland-cursor`;
  - do not force X11;
  - run an extract-and-audit step in CI (Handy's `build.yml` does this);
  - test on Ubuntu 26.04, Fedora, Arch, plus Hyprland or Niri.

**.deb / .rpm**
- Tauri's bundler produces both natively. They use the **system** WebKitGTK, so they avoid every bundling failure above. The Handy deb is 33 MB.
- Signing:
  - the rpm must be GPG-signed (`rpmsign`; tauri-action accepts `TAURI_SIGNING_RPM_KEY`, as in Handy's `build.yml`);
  - the deb has no install-time signature requirement.
- Native packages can ship a udev rule, which AppImage cannot. A rule such as `KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess"` lets the logged-in user use evdev/uinput without joining the `input` group. Steam's `60-steam-input.rules` does this for uinput, and Fedora has argued about the security trade-off ([Fedora Workstation #467](https://pagure.io/fedora-workstation/issue/467), acc. 2026-12-24). *Inference:* this is the main reason deb/rpm are the primary Linux formats for a hotkey/injection app. Whether to grant uinput at all is a decision for the input-layer worker.
- Build the deb against the oldest supported WebKitGTK; Handy builds its deb on ubuntu-22.04. The `ubuntu-22.04` runner image is fully unsupported from **2027-04-17** ([runner-images release notes](https://newreleases.io/project/github/actions/runner-images/release/ubuntu22%2F20260714.228), 2026-07-14), so use a `ubuntu:22.04` or `debian:12` **container** on an ubuntu-24.04 runner.

**AUR.** Ship a `voiceflow-bin` PKGBUILD that repacks the deb, and build with the updater disabled (see 5.2). Handy's AUR users got a broken `pkexec dpkg -i` update prompt ([Handy #2115](https://github.com/cjpais/Handy/issues/2115), 2026-09-19).

**Flatpak / Flathub: defer.**
- *Sandbox.* Flatpak upstream deliberately does not expose `/dev/uinput` ("lets the caller create virtual gamepads, but also virtual keyboards and mice", quoted in [hush #109](https://github.com/andymai/hush/issues/109), 2026). evdev hotkeys need `--device=all`.
- *Portal-only route.* It is GlobalShortcuts for the hotkey plus RemoteDesktop/libei for typing ([vocalinux PR #885](https://github.com/VocaHQ/vocalinux/pull/885); [Scribe on flatpark](https://github.com/flatpark/flatpark/pull/1939), 2026). It works on GNOME and KDE only:
  - wlroots, Hyprland, niri and COSMIC lack a RemoteDesktop portal, and X11 sessions lack both portals ([vinoWhisper v1.8.0](https://github.com/karanshukla/vinoWhisper/releases/tag/v1.8.0); [TypeWhisper PR #33](https://github.com/TypeWhisper/typewhisper-linux/pull/33), 2026);
  - KWin 6.6 drops modifier keysyms from the portal (TypeWhisper #33).
- *Audio monitor capture* for Meeting Mode goes through `--socket=pulseaudio`. It does not need extra devices.
- *Policy.* Flathub banned AI-assisted submissions on 2026-05-29, then reportedly switched to disclosure on 2026-10-08 ([linuxiac](https://linuxiac.com/flathub-now-rejects-ai-assisted-apps-and-submissions/); [secondary report](https://wimantis.ninja/flathub-drops-its-ai-app-ban-requires-disclosure-instead/), unverified). Vocalinux's listing was closed on policy grounds and now ships from a self-hosted remote ([vocalinux.com/flatpak](https://vocalinux.com/flatpak/), acc. 2026-12-24).
- *Runtime risk.* WebKitGTK inside the GNOME runtime is a moving target: 2.54 broke focus in one app ([Plex forum](https://forums.plex.tv/t/plexamp-desktop-linux-window-focus-issues/943167), 2026).
- *Plan:* revisit in 2.1 once the input layer has a portal backend.

**Snap: skip.** Classic confinement is granted only as a last resort. The YazSes dictation snap ended up strict, using the manually connected `raw-input` interface, and its injection works on X11 only ([snapcraft forum](https://forum.snapcraft.io/t/classic-confinement-request-for-yazses/51456); [classic policy](https://snapcraft.io/docs/reference/administration/reviewing-classic-confinement-snaps/), acc. 2026-12-24).

**Nix:** let the community package it, or add a flake later (Handy precedent). Not a 2.0.0 deliverable.

---

## 3. macOS

- **Signing is effectively mandatory.**
  - macOS Sequoia removed the Control-click Gatekeeper override; unsigned or un-notarized apps need a trip to System Settings ([Apple developer news](https://developer.apple.com/news/?id=saqachfa), 2024-08).
  - Homebrew deprecated casks that fail Gatekeeper, scheduled them to be disabled in September 2026, and removed `--no-quarantine` in 5.0.0 ([Homebrew 5.0.0](https://brew.sh/2025/11/12/homebrew-5.0.0), 2025-11-12; [Homebrew 6.0.0](https://brew.sh/2026/06/11/homebrew-6.0.0/), 2026-06-11).
  - Needs the Apple Developer Program at $99/yr ([Windows Central comparison](https://www.windowscentral.com/microsoft/windows-11/microsoft-store-drops-fees-for-individual-developers-apple-still-charges-usd99-per-year), 2025-09).
- **Signing protects permissions across updates.** TCC (Accessibility, Microphone, Input Monitoring) keys on the code signature's designated requirement. Ad-hoc signed builds lose their grants on every update ([Apple DTS forum](https://developer.apple.com/forums/thread/795739), acc. 2026-12-24). A dictation app that re-asks for Accessibility after each update is broken UX, so use a stable Developer ID from 2.0.0 onward.
- **Notarize in CI** with tauri-action plus an App Store Connect API key (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`) and `APPLE_CERTIFICATE`/`APPLE_SIGNING_IDENTITY` ([Tauri macOS signing](https://v2.tauri.app/distribute/sign/macos/), acc. 2026-12-24). Handy's `build.yml` imports the p12 into a temporary keychain the same way.
- **Universal vs per-arch: ship per-arch.**
  - Handy's split is 79k arm64 vs 6.4k x64 DMG downloads (**measured**).
  - A universal binary would double the arm64 user's download for a shrinking Intel base. macOS 26 Tahoe is the last release for Intel Macs ([Six Colors](https://sixcolors.com/post/2025/06/macos-tahoe-is-the-last-release-to-support-intel/), 2025-06).
  - GitHub's last x86_64 macOS image (`macos-15-intel`) runs until about August / Fall 2027 ([GitHub changelog](https://github.blog/changelog/2025-09-19-github-actions-macos-13-runner-image-is-closing-down/), 2025-09-19). Handy instead cross-builds x86_64 on an arm runner (`--target x86_64-apple-darwin`).
  - Intel builds are CPU-only. Handy notes ggml-metal shader compilation problems and little speed gain on Intel ([Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)).
- **Homebrew:**
  - start with a cask in an own tap (`infiniV/homebrew-tap`), bumped by CI;
  - submit to homebrew/cask once notability thresholds are met;
  - because the app is signed and notarized, the Gatekeeper disable rule does not apply.
- Mac App Store: no. Sandboxing conflicts with global input injection (*inference*).

---

## 4. Windows

- **NSIS over MSI:**
  - NSIS defaults to a per-user install in `%LOCALAPPDATA%` with no admin rights ([Tauri Windows installer docs](https://v2.tauri.app/distribute/windows-installer/), 2026-12-22);
  - it supports `installerHooks` (`NSIS_HOOK_PREINSTALL`/`POSTINSTALL`/`PREUNINSTALL`/`POSTUNINSTALL`), which the v1 migration needs (section 7);
  - it is half the size of the MSI in Handy (16.4 vs 31.4 MB), and Handy's users pick it 11:1;
  - MSI can only be built on Windows (WiX v3) (same page).
  - Ship MSI later only if an enterprise asks.
- **WebView2:**
  - Win10 (April 2018+) and Win11 include the runtime;
  - the `downloadBootstrapper` mode adds 0 MB, `embedBootstrapper` ~1.8 MB, `offlineInstaller` ~127 MB, `fixedVersion` ~180 MB (same Tauri page, 2026-12-22);
  - use `downloadBootstrapper`, or `embedBootstrapper` for safety on stripped LTSC images.
- **MSIX / Microsoft Store: optional channel, not primary.**
  - Store-submitted MSIX packages are signed by the Store for free, and registration is free for individuals in most markets since 2025-09 ([Windows dev blog](https://blogs.windows.com/windowsdeveloper/2025/09/10/free-developer-registration-for-individual-developers-on-microsoft-store/), 2025-09-10; [distribution paths](https://learn.microsoft.com/en-us/WINDOWS/APPS/package-and-deploy/choose-distribution-path), acc. 2026-12-24). Microsoft documents a Tauri path through winapp CLI ([Tauri guide](https://learn.microsoft.com/et-ee/windows/apps/dev-tools/winapp-cli/guides/tauri)).
  - MSIX package identity may complicate low-level keyboard hooks and autostart. This is unverified and needs a spike.
  - It is a useful fallback if code-signing eligibility fails (risk R1).
- **Code signing:**
  - Windows 11 Smart App Control blocks unknown unsigned apps entirely ([Tauri Windows signing](https://v2.tauri.app/distribute/sign/windows/), 2026-10-27).
  - EV certificates no longer grant instant SmartScreen reputation; reputation builds per file and publisher over time ([Microsoft Learn: SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation), acc. 2026-12-24).
  - Options, in order:
    1. **Azure Artifact Signing** (formerly Trusted Signing): $9.99/mo Basic. *Individuals only in the US/Canada*; organizations in the US/CA/EU/UK ([itwriting.com](https://www.itwriting.com/blog/12462-getting-started-with-azure-artifact-signing.html); [devclass](https://www.devclass.com/security/2026/01/14/code-signing-windows-apps-may-be-easier-and-more-secure-with-new-azure-artifact-service/4079554), 2026-01-14). Wire it via `signCommand` with `artifact-signing-cli` (Tauri docs). Handy uses `trusted-signing-cli`.
    2. **SignPath Foundation** (free for OSS): VoiceFlow is MIT and public, so it qualifies in principle. Conditions: an automated build from the public repo, MFA, no proprietary components, an attribution line, and SignPath as publisher ([signpath.org](https://signpath.org/), acc. 2026-12-24).
    3. An OV certificate on a cloud HSM (~$300–500/yr; [klarseal](https://klarseal.com/compare/azure-artifact-signing-vs-ev-code-signing/), acc. 2026-12-24).
- **winget:** submit with `winget-releaser` / Komac from the release workflow. It needs a classic PAT. Name the installer with an explicit `-x64` suffix, because the NSIS stub is x86 and confuses arch detection ([winget-releaser](https://github.com/marketplace/actions/winget-updater); [Komac README](https://raw.githubusercontent.com/russellbanks/Komac/main/README.md), acc. 2026-12-24). Tauri's NSIS runs silently with `/S`.
- **Scoop:** add an `extras` bucket manifest later, and let the community own it. Low value for 2.0.0.
- **ARM64:** Handy ships it (2.4k downloads), but ggml-vulkan does not build under clang-cl, so it is CPU-only (Handy Cargo.toml). Defer to 2.1.
- **VC++ runtime:** bundle app-local, as Handy does (`build.yml` "Locate VC++ runtime redist"). Otherwise clean machines fail.

---

## 5. Auto-update

### 5.1 Per framework

| Updater | Win | macOS | Linux | Signing | Deltas |
|---|---|---|---|---|---|
| **tauri-plugin-updater** (2.14.1) | NSIS, MSI | `.app.tar.gz` | AppImage; **deb + rpm since 2.10.0** (deb since 2.1.0) ([changelog](https://github.com/tauri-apps/tauri-plugin-updater/blob/v2/CHANGELOG.md), acc. 2026-12-24) | Mandatory minisign-style key pair via `tauri signer generate`, cannot be disabled ([Tauri updater docs](https://v2.tauri.app/plugin/updater/), 2026-12-21) | No. A third-party `tauri-plugin-updater-plus` adds blockmaps for Tauri v3 ([announcement](https://users.rust-lang.org/t/announcement-tauri-plugin-updater-plus-electron-style-blockmap-differential-updates-for-tauri-v3/143913)) |
| **electron-updater** | NSIS | dmg/zip | AppImage (blockmap deltas), deb, rpm, pacman (beta) ([electron.build auto-update](https://www.electron.build/docs/features/auto-update), acc. 2026-12-24) | Code signature on Win/mac; `allowUnverifiedLinuxPackages` for deb/rpm | Yes (blockmap) |
| **Velopack** | Setup + nupkg | yes | **AppImage only**, no Linux installer ([Velopack Linux docs](https://docs.velopack.io/packaging/operating-systems/linux), acc. 2026-12-24) | n/a | Yes (delta nupkg). Framework-agnostic with a Rust crate |
| **Sparkle 2** | — | yes | — | EdDSA required | Yes ([Sparkle docs](https://sparkle-project.org/documentation/upgrading/)). A `tauri-plugin-sparkle-updater` exists ([lib.rs](https://lib.rs/crates/tauri-plugin-sparkle-updater)) |

Notes on the table:
- The Tauri docs page still lists only AppImage for Linux. The deb/rpm path is real, though: Handy's `latest.json` carries per-bundle keys, **measured** as `linux-x86_64-deb`, `linux-x86_64-rpm`, `linux-x86_64-appimage`, `windows-x86_64-nsis` and `darwin-aarch64-app`, generated by tauri-action.
- Windows: the app exits before the installer runs. `installMode: passive` is the default (Tauri updater docs).
- Electron on Linux: AppImages on Ubuntu 24.04+ hit the AppArmor restriction on unprivileged user namespaces, which kills Chromium's sandbox unless the app gets an AppArmor profile or runs with `--no-sandbox` ([Ubuntu discourse](https://discourse.ubuntu.com/t/understanding-apparmor-user-namespace-restriction/58007), acc. 2026-12-24). Tauri/WebKitGTK does not hit this.

### 5.2 Recommended v2 strategy (Tauri)

1. Host `latest.json` and the `.sig` files on GitHub Releases, with endpoint `https://github.com/infiniV/VoiceFlow/releases/latest/download/latest.json` (Handy pattern). Add a second `beta.json` channel for pre-releases.
2. At startup, detect the install type:
   - `$APPIMAGE` set → AppImage self-replace;
   - running from a dpkg- or rpm-owned path → deb/rpm;
   - `%LOCALAPPDATA%` → NSIS;
   - `/Applications` → mac.
3. Self-update silently in the background for AppImage, NSIS and macOS, then prompt "Restart to update" when idle. Never update mid-recording or mid-Meeting.
4. deb/rpm: in 2.0.0, show "update available" with a one-click install through the plugin's pkexec path. Plan a signed apt/dnf repo (e.g. GitHub Pages or openSUSE Build Service) for 2.1 so the system package manager owns updates.
5. Add a **compile-time** `VOICEFLOW_DISABLE_UPDATER` flag for AUR, Nix and Flatpak builds (Handy uses `HANDY_DISABLE_UPDATER`, [#2115](https://github.com/cjpais/Handy/issues/2115)).
6. AppImage update must fully exit the old process tree, including the AppImage wrapper. Handy saw a stale process that later hung dictation ([Handy #2560](https://github.com/cjpais/Handy/issues/2560), 2026-11-24). Add `.zsync` and `X-AppImage-UpdateURL` metadata so AppImage managers work ([Handy #2684](https://github.com/cjpais/Handy/issues/2684)).
7. Keep the updater private key in two offline places. *Inference:* losing it strands every installed client, because rotation requires shipping a new pubkey in an update signed by the old key.
8. Model files are versioned separately from app updates (section 7). An app update never re-downloads models.

---

## 6. GPU packaging strategy

**Measured release-asset sizes (compressed archives):**

| Build | Linux x64 | Windows x64 |
|---|---|---|
| llama.cpp b13683 CPU (2026-12-24) | 23 MB | 26 MB |
| llama.cpp b13683 **Vulkan** | **28 MB** | **29 MB** |
| llama.cpp b13683 CUDA 13.5 (kernels only) | 217 MB | 219 MB |
| + matching `cudart` runtime archive | +423 MB | +406 MB |
| whisper.cpp b5907 CPU (2026-11-20) | 9 MB | 8 MB |
| whisper.cpp b5907 CUDA 12.4 | — | 701 MB |
| onnxruntime 1.32.0 CPU (2026-11-13) | 12 MB | 92 MB (zip) |
| onnxruntime 1.32.0 gpu_cuda13 | 234 MB | 306 MB |

**Conclusions:**
- **Vulkan adds about 3–5 MB compressed.** It covers NVIDIA, AMD and Intel on Windows and Linux through the user's driver. A Windows Vulkan spike reported 77→82 MB installer growth, with +64 MB installed, mostly shaders ([trailmix PR #11](https://github.com/TheRealEminem/trailmix/pull/11), 2026).
- **CUDA adds 400–700 MB.** It is the "giant download" the brief rules out.
- **Use ggml dynamic backends** (`GGML_BACKEND_DL=ON`, `GGML_CPU_ALL_VARIANTS=ON`, `BUILD_SHARED_LIBS=ON`). They ship `ggml-cpu-<isa>.so/.dll` modules plus `ggml-vulkan`. A backend whose runtime is missing (no Vulkan loader or driver) is skipped, not fatal. The app must call `ggml_backend_load_all*` itself; whisper.cpp does not ([audio-graph #713](https://github.com/Codeseys-Labs/audio-graph/issues/713); [ggml #1120](https://github.com/ggml-org/ggml/issues/1120), acc. 2026-12-24).
- *Variants on the CPU module* also fix the "built with `-march=native`" portability hazard. Handy pins `GGML_NATIVE=OFF` for static builds.
- **Per-OS:**
  - Win x64 and Linux x64: dynamic CPU variants + Vulkan;
  - macOS arm64: static Metal;
  - macOS x64: static CPU;
  - Linux/Windows arm64: static CPU, later.
  - On Linux, **never bundle `libvulkan.so.1`** (Handy #1852).
- **Device selection:**
  - prefer the discrete GPU over the iGPU, and expose a GPU picker;
  - catch backend init failures and fall back to CPU.
  - Handy crashed with "Rust cannot catch foreign exceptions" when the Intel iGPU was Vulkan0 ([Handy #1137](https://github.com/cjpais/Handy/issues/1137), 2026-03-24). *Inference:* consider running inference in a child process so a driver abort does not kill the tray app and hotkey.
- **Optional CUDA pack (post-2.0, only if benchmarks show Vulkan materially slower on NVIDIA):**
  - ship `ggml-cuda` as a separately downloaded, signed, checksummed module into the app data dir, loaded by the same backend loader;
  - v1 already did this for cuDNN on Windows (`src-pyloid/services/cudnn_downloader.py` → `~/.VoiceFlow/cuda/`).
- **If the engine choice lands on ONNX** (e.g. Parakeet via onnxruntime or sherpa-onnx):
  - CPU is small on Linux (12 MB);
  - DirectML is in sustained engineering, with new Windows work moving to WinML ([ORT DirectML EP](https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider.html), acc. 2026-12-24); onnxruntime-directml has had no release since 1.24.4 ([stemma PR #336](https://github.com/cyanidesayonara/stemma/pull/336), 2026);
  - CUDA EP packages are 234–443 MB.
  - GPU on ONNX is therefore costlier to package than ggml+Vulkan. *Inference:* prefer ggml for the GPU path, even if a second ONNX CPU engine is added for specific models.

---

## 7. First-run model download and the v1 → v2 upgrade

### 7.1 Model sources and sizes

Source repo: `ggerganov/whisper.cpp` on Hugging Face (**measured** via HF API, MB):

| Model | Size |
|---|---|
| base.en-q5_1 | 57 |
| small.en-q5_1 | 181 |
| medium.en-q5_0 | 514 |
| large-v3-turbo-q5_0 | 547 |
| large-v3-turbo-q8_0 | 834 |
| large-v3-turbo (f16) | 1549 |
| large-v3 (f16) | 2952 |

### 7.2 First-run flow

1. The install is about 15–35 MB with no model. On launch, onboarding runs, and the download starts as early as possible in parallel with the permission steps.
2. **Hardware probe** (ggml device enumeration, RAM, VRAM) recommends a default:
   - GPU detected: large-v3-turbo-q5_0 (547 MB);
   - CPU only: small.en-q5_1 or base.en-q5_1.
3. **Quick start:** fetch the 57 MB base model first so dictation works in under a minute, then fetch the recommended model in the background and hot-swap when it verifies (*inference*; mirrors v1's model-recovery UX).
4. **Download engine:**
   - plain HTTPS from `https://huggingface.co/<repo>/resolve/<pinned-commit-sha>/<file>`;
   - write to `<file>.part` with HTTP `Range` resume, then verify **SHA-256 from an app-embedded catalog**, then do an atomic rename;
   - retry with backoff on 403 (expired signed CDN URL — re-resolve) and 429.
   - HF moved storage to Xet. Signed CDN URLs need correct Range headers, hostnames may change, and users report resume failures in the Xet client path ([Xet download protocol](https://huggingface.co/docs/xet/download-protocol); [HF forum resume thread](https://discuss.huggingface.co/t/download-resume-possibility/180468); [HF rate limits via Hub docs](https://huggingface.co/docs/hub/xet), acc. 2026-12-24).
   - Keep the downloader dumb, owned by the app, and testable. Handy uses a fork of `hf-hub` with cancellable downloads (Cargo.toml).
5. **Mirrors:**
   - The catalog lists ordered URLs: HF first, then a GitHub Releases `models-v1` tag. GitHub has no bandwidth limit for release assets but caps files at 2 GiB, so large-v3 f16 (2952 MB) cannot be mirrored unsplit ([GitHub docs: large files](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github), acc. 2026-12-24).
   - Honor `HF_ENDPOINT` and offer a user-set mirror base URL for regions where HF is blocked.
6. **Storage:** use the local, non-roaming app data dir, user-overridable in Settings:
   - Linux: `$XDG_DATA_HOME/voiceflow/models` (`~/.local/share/...`);
   - macOS: `~/Library/Application Support/<bundle-id>/models`;
   - Windows: `%LOCALAPPDATA%\<id>\models`, not Roaming, or roaming profiles would sync gigabytes.
   - *Inference:* avoid `~/.cache`, because cache cleaners delete it.
7. **Offline install:**
   - "Import model file…" verifies the file's SHA-256 against the catalog and copies or hardlinks it;
   - a `VOICEFLOW_MODELS_DIR` env var / CLI flag supports pre-seeded machines.
8. **Reusing an HF cache:**
   - scan `~/.cache/huggingface/hub/models--ggerganov--whisper.cpp/snapshots/*/` (and `$HF_HUB_CACHE`/`$HF_HOME`) for matching ggml files, verify the hash, and use them in place or hardlink them ([HF cache layout](https://huggingface.co/docs/hub/local-cache), acc. 2026-12-24).
   - **v1's cache cannot be reused by a ggml engine.** v1 stores CTranslate2 models (`Systran/faster-whisper-*`, `mobiuslabsgmbh/faster-whisper-large-v3-turbo` per `src-pyloid/services/model_catalog.py`). Offer to delete those folders to reclaim disk, showing the exact paths and sizes. Reuse is only possible if v2 picks a CTranslate2 engine.

### 7.3 v1 → v2 upgrade path

v1 state: everything under `~/.VoiceFlow/`:
- `VoiceFlow.db`, `recordings/`, `secrets.json` (0600), `cuda/` and `VoiceFlow.log`, per `src-pyloid/services/database.py`, `recording/secrets.py`, `logger.py` and `gpu.py`;
- the HF cache under `~/.cache/huggingface/hub`;
- on Windows, an Inno Setup install with `AppId={B8F3A7C2-4D5E-6F01-2345-6789ABCDEF01}`, `PrivilegesRequired=lowest` with a dialog override, and an optional `HKCU\...\Run\VoiceFlow` autostart value (`installer/voiceflow.iss`);
- v1 has no updater, so v1 users must download v2 manually.

**All OSes, in the app (first run of v2):**
- if `~/.VoiceFlow/VoiceFlow.db` exists, offer "Import from VoiceFlow 1.x";
- **copy** the DB into the v2 schema through a tested migration; never open v1's DB in place;
- import `secrets.json` into the OS keychain;
- move recordings (a rename on the same filesystem, otherwise copy and verify) or keep referencing them in place;
- write `~/.VoiceFlow/MIGRATED_TO_V2` and leave the rest untouched;
- a later "Clean up v1 data" button deletes `~/.VoiceFlow/cuda`, the v1 logs and the v1 HF model folders.
- *Inference:* never auto-delete user data in an installer.

**Windows:** an NSIS `NSIS_HOOK_PREINSTALL`:
- finds v1's uninstall key (`...\Uninstall\{B8F3A7C2-...}_is1` in HKCU, then HKLM);
- kills `VoiceFlow.exe`;
- runs v1's `unins000.exe /VERYSILENT /SUPPRESSMSGBOXES`. The v1 uninstaller only removes `{app}`, so data in `~/.VoiceFlow` survives;
- deletes the v1 `Run\VoiceFlow` value before v2's autostart plugin writes its own.
- If v1 was a per-machine install, the uninstaller needs elevation, so tell the user and continue without it.
- Avoid two "VoiceFlow" rows in Apps & Features.

**macOS:**
- v1 was a manual, unsigned DMG. v2 overwrites `/Applications/VoiceFlow.app`.
- If the bundle id changes, TCC grants have to be re-requested anyway; onboarding must include the permission steps.

**Linux:**
- v1 AppImage and tarball installs are user-managed files.
- v2 first run looks for `~/.config/autostart/*VoiceFlow*.desktop` and `~/.local/share/applications/*VoiceFlow*.desktop` that point at an old AppImage path, and offers to replace them.
- The deb/rpm should use a different desktop-file id than any AppImage-integrated one, e.g. reverse-DNS `io.github.infiniv.VoiceFlow`, matching v1's metainfo id.

---

## 8. CI outline (GitHub Actions)

The repo is public (**measured**), so standard hosted runners cost nothing. Handy's equivalent matrix takes 17–24 min per job in parallel (**measured**). The v1 ubuntu and windows jobs have a 30-min timeout.

```yaml
# .github/workflows/release.yml (outline)
on: { push: { tags: ['v*'] }, workflow_dispatch: {} }
jobs:
  preflight:            # ubuntu-24.04: version-file consistency, tag == app version (keep v1's guard),
                        # create DRAFT release, export version
  build:
    needs: preflight
    strategy: { fail-fast: false, matrix: { include: [
      { os: ubuntu-24.04, container: 'ubuntu:22.04', target: x86_64-unknown-linux-gnu, bundles: 'deb,rpm,appimage' },
      { os: windows-latest, target: x86_64-pc-windows-msvc, bundles: nsis },
      { os: macos-latest,  target: aarch64-apple-darwin, bundles: 'app,dmg' },   # Metal
      { os: macos-latest,  target: x86_64-apple-darwin,  bundles: 'app,dmg' },   # cross-compiled, CPU only
    ]}}
    steps:
      - checkout; setup pnpm/node (cache: pnpm); rust toolchain (+ target)
      - rust cache: swatinem/rust-cache on PR builds ONLY; release builds compile clean (Handy rationale: no stale native libs)
      - Linux: apt webkit2gtk-4.1-dev, libayatana-appindicator3-dev, librsvg2-dev, patchelf, libasound2-dev, vulkan headers + glslc
      - Windows: humbletim/install-vulkan-sdk (cache: true); stage VC++ redist app-local
      - macOS: import Developer ID p12 into temp keychain; write App Store Connect .p8
      - tauri-apps/tauri-action: TAURI_SIGNING_PRIVATE_KEY(+_PASSWORD), APPLE_*, TAURI_SIGNING_RPM_KEY,
          Windows signCommand -> artifact-signing-cli | SignPath submit step; uploads assets + merges latest.json
      - Linux post: extract AppImage -> drop libvulkan/libwayland-* -> repack with appimagetool --runtime-file <static type2 runtime>
          -> re-sign .sig -> add .zsync + X-AppImage-UpdateURL
      - audit: bundle contains ggml-cpu-* + ggml-vulkan modules and NOT libvulkan.so.1; ldd shows no "not found";
          no RWE GNU_STACK (keep v1's execstack check)
  smoke:                # needs build; one job per distro container: debian:12, ubuntu:26.04 (apt install ./x.deb),
                        # fedora:latest (dnf install signed rpm with enforcement ON), archlinux (AppImage --appimage-extract-and-run --version)
                        # Windows: silent install /S, launch --version, silent uninstall; macOS: spctl -a -vv, stapler validate
  publish:              # manual approval environment; attach SHA256SUMS + actions/attest-build-provenance; un-draft
  post-publish:         # winget-releaser (Komac, classic PAT), bump homebrew tap cask, bump AUR voiceflow-bin, (later) apt/dnf repo
```

Secrets needed:
- `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD`;
- `APPLE_CERTIFICATE`/`_PASSWORD`, `APPLE_API_ISSUER`/`APPLE_API_KEY`/.p8, `KEYCHAIN_PASSWORD`;
- `AZURE_CLIENT_ID`/`TENANT_ID`/`CLIENT_SECRET` (or the SignPath token);
- the RPM GPG key;
- `WINGET_TOKEN`, a tap token and an AUR SSH key.

Caching:
- pnpm store, cargo registry and git, the Vulkan SDK, and the `artifact-signing-cli` binary (Handy caches `trusted-signing-cli`).
- Optionally sccache.

---

## 9. Risk list (highest first)

| # | Risk | Mitigation |
|---|---|---|
| R1 | **Windows signing eligibility.** Artifact Signing is open to individuals only in the US/Canada. Unsigned builds are blocked by Smart App Control and warned by SmartScreen. | Decide the signing route now. If not eligible: SignPath Foundation (OSS), an OV cert on a cloud HSM, or Store MSIX. Build reputation with consistent signing. |
| R2 | **Apple costs and timing.** $99/yr; without notarization, Sequoia friction plus the Homebrew disable rule. Changing the signing identity later wipes TCC grants. | Enroll before the 2.0.0 beta and sign from the very first public build. |
| R3 | **AppImage WebKitGTK breakage** (EGL/Mesa 26, Wayland libs, GTK init, bundled Vulkan loader). | Make deb/rpm primary. Exclude the libs, use the static runtime, and test on a compositor matrix. Document `.deb` as the recommended path on Ubuntu/Debian. |
| R4 | **Unsigned RPM refused** on Fedora 44/45+ and RPM 6 distros. | GPG-sign in CI. The smoke test installs with enforcement on. |
| R5 | **ubuntu-22.04 runner retired 2027-04-17.** glibc floor drift if moved to 24.04 (2.39). | Build Linux inside a `ubuntu:22.04`/`debian:12` container now. |
| R6 | **Vulkan device-selection crashes** (iGPU chosen, driver exceptions across FFI). | Prefer the dGPU, add a GPU picker, a CPU fallback, and possibly an inference subprocess. |
| R7 | **Updater on package-manager installs** (pacman, Nix) and AppImage stale processes. | Compile-time disable flag, install-type detection, full process-tree exit. |
| R8 | **HF/Xet download fragility** (resume, 403 signed-URL expiry, 429, hostnames change). | Own downloader with Range resume, SHA-256, re-resolve on 403, a GitHub mirror and manual import. |
| R9 | **Lost updater private key** strands every install. | Two offline backups. Document a key-rotation release procedure. |
| R10 | **Flatpak/Snap expectations** from Atomic/Ubuntu users; Flathub AI-assisted-code policy. | AppImage covers Atomic for 2.0. Portal-only Flatpak in 2.1, with AI-use disclosure if the policy requires it. |
| R11 | **Intel Mac CI end** (Aug/Fall 2027) and macOS 27 being Apple-silicon-only. | Cross-compile x86_64 on arm runners now. Plan to drop Intel in 2.x. |
| R12 | **Framework churn.** Tauri 3.0 alpha.7 shipped 2026-12-13 (**measured**). | Pin Tauri 2.x for 2.0.0 and track 3.0 separately. |
| R13 | **v1 coexistence.** Two Windows uninstall entries, duplicate autostart, orphaned 1–3 GB CTranslate2 models. | NSIS pre-install hook plus an in-app import/cleanup (section 7.3). |
| R14 | **Distro WebKitGTK spread** (Ubuntu 22.04 vs 26.04 2.52) changes rendering and perf for deb/rpm. | CI smoke tests on the oldest and newest. Handy keeps a WebKit-version renderer policy (`webkit_renderer.rs`). |

---

## 10. Open questions for the planner

1. Is the maintainer a US/CA individual, an organization, or neither? This decides R1.
2. Is the engine ggml (whisper.cpp / transcribe-cpp) or ONNX? Section 6 assumes ggml for the GPU path.
3. Should deb/rpm ship a `uaccess` uinput udev rule, or should the input layer stay portal/XTEST-only? This is a security trade-off for the input worker.
4. Should v2 keep the v1 Windows identity (name "VoiceFlow", same autostart key) or take a fresh reverse-DNS identifier everywhere? Recommended: fresh identifier `io.github.infiniv.VoiceFlow`, with v1 removed by the hook.

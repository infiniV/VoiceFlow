# Packaging and releases

`linux/` holds what the deb and rpm add to the app: the uinput rule, the script that applies it, and two desktop files.

The rule gives `/dev/uinput` to the person signed in at the screen (`uaccess`), to nobody else, and to no group. It is how
VoiceFlow pastes on GNOME and KDE. The price: any program that person runs can then send key presses to any window, which
Wayland otherwise prevents. The package description says so, and the rule file says how to refuse. An AppImage installs no
rule; it asks GNOME or KDE for permission instead, or shows the command. `verify-linux.sh` refuses a wider rule.

`voiceflow.desktop` is the launcher entry. `io.github.infiniv.VoiceFlow.desktop` is hidden; the desktop portal looks for a
file with that name before it accepts our hotkey. Neither starts VoiceFlow at login: the app does that when asked.

`build-linux.sh` and the release workflow set `VOICEFLOW_CHANNEL=release`. A build without it is "VoiceFlow Dev", with its own
folder, ids and keys, and `verify-linux.sh` refuses to ship it.

| Do | Command |
|---|---|
| Test the checks (about 20 s, no Rust build) | `python3 scripts/release/test_release.py` |
| Check the workflows | `scripts/ci/lint-workflows.sh` |
| Check that versions agree | `scripts/release/preflight.sh` |
| See that a build uses the release data folder and names | `scripts/release/is-release.sh BINARY` |
| Build the packages, in Debian 12 | `docs/v2/LAPTOP-CHECKS.md`, U11 |
| Check built packages | `scripts/release/verify-linux.sh dist-release` |
| Start an unpacked package, nothing on screen, nothing installed | `scripts/release/start-headless.sh UNPACKED/usr/bin/voiceflow` |

A build outside Debian 12 is good for checking, never for shipping: it needs a newer glibc than users have. It also needs
`VULKAN_SDK`, the SDK that `scripts/release/linux-deps.sh` unpacks, and `MAX_GLIBC` for `verify-linux.sh`.

Release builds are stripped. To read a crash inside a library later, build with `CARGO_PROFILE_RELEASE_STRIP=false`, keep that
`voiceflow` binary of every release, and strip the copy that ships. Our own crash file names the place in the source without it.
No minidumps: they hold memory, so also speech.

## Setup before the first release

Pull request builds need none of this. Nothing is released until all of it exists and someone starts the workflow.

1. **Environments** (GitHub, Settings, Environments). `signing`: allow only `v*` tags. `release`: a required reviewer.
2. **Updater key.** `pnpm -C app exec tauri signer generate -w voiceflow.key`. Keep two offline copies: losing it strands every
   installed copy. In `signing`: `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Put the whole text of
   `voiceflow.key.pub` into `crates/vf-update/update-key.pub` and commit it; never the other file. Until then the app has no
   updates and says so, and the Release workflow refuses to publish. In the same commit add the update check to the privacy table
   in `README.md`; `scripts/lint-docs.mjs` asks for it.
3. **rpm key.** A GPG signing key without a passphrase. In `signing`: `RPM_GPG_KEY`.
4. **Windows, optional.** Without it the installer is unsigned, as in version 1, and Windows warns about it; `README.md` says so.
   To sign: apply at signpath.org (free for open source). Project `voiceflow`, policy `release-signing`, artifact
   configurations `binaries` and `installer`. Repository variable `SIGNPATH_ORGANIZATION_ID`; in `signing`: `SIGNPATH_API_TOKEN`.
5. **macOS, optional.** Without it the build is only ad-hoc signed: people have to allow it by hand the first time, and may have to
   give Accessibility again after an update; `README.md` says so. To sign: Apple Developer Program, 99 dollars a year. In `signing`: `APPLE_CERTIFICATE` (the p12
   in base64), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8`.
6. **Updates.** A branch `updates`, served by GitHub Pages. The Promote workflow writes to it.
7. Turn on immutable releases.

## Releasing

1. Set the version in `Cargo.toml`, `app/package.json` and `app/src-tauri/tauri.conf.json`, and refresh `Cargo.lock`. Add the
   section to `CHANGELOG.md`. `scripts/release/preflight.sh vX.Y.Z` must pass.
2. Push the tag `vX.Y.Z`. Nothing starts by itself.
3. Actions, Release, Run workflow: choose the tag, tick `publish`, and `macos` for the Mac build. Approve the `release` step after looking at the files.
4. Actions, Promote: offer it to 5, 25, then 100 percent. `stop` makes it 0: nobody gets it any more, also not with "Check
   now", and a copy that has it downloaded drops it at its next check, within 6 hours. There is no downgrade.

## For people who package VoiceFlow

Where a package manager updates the app (AUR, Nix, a distribution), build with `--no-default-features` and the features you
want. The updater is then not in the program, and Settings says that the package manager does it. The deb and the rpm of a
release have it in: they can't replace themselves, so they only say that a new version is there, with the link.

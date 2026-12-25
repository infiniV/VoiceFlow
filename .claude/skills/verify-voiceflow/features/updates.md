# Updates

VoiceFlow looks for a new release once a day, downloads it while nobody talks, and installs it when the user quits or presses "Install and restart". A release goes to 5, 25, then 100 percent of the copies and can be stopped. A deb or rpm only says that there is a new version, with the link. A build of a checkout and a test folder never look.

## Sub-features

- `rollout` a copy with `bucket` below the percentage gets the release by itself, the others only with "Check now", and at 0 nobody does.
- `refused` a wrong signature, an older list, a cut-off download and a full disk leave the program as it was.
- `waits` no check, download or installation during a dictation, a meeting or work on a file.
- `install` on quit without a new start, or at once with one. The copy of the database exists before the new version changes it.
- `off` the switch, "Stay offline", and a build without the updater.

## How to get to it (user POV)

- Settings, VoiceFlow, "Updates": the switch, the last check, "Check now", and "Install and restart" once one is ready.
- From a deb or rpm: a notice in the window with "Get it here".

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md`, Linux on x86_64, FUSE, `mksquashfs`, node and pnpm. The first run downloads the AppImage runtime, checked by hash.

- **All of it.** Run `scripts/e2e-updates.sh /tmp/voiceflow-verify/updates`. Every line starts with `PASS updates.`; the folder has the log of every case. `VF_CASES="later stopped"` runs some.
- **State.** Run `scripts/vf-agent call updates`. A plain test folder says `{"Off":"NotInstalled"}`, and `update_check` fails with code `updates_off`.
- **The rules alone.** Run `cargo test -p vf-update`. 15 tests against a server of their own, one for staying offline, 5 inside the crate.

## Gotchas

- `VOICEFLOW_UPDATES` works only in an `e2e` build on a test folder, and only with a `http://127.0.0.1:` address. Never point a test at the real list.
- Keys are made for each run and deleted with it. `scripts/lint-repo.mjs` refuses a private key in the repo.
- After "Install and restart" the new process is not in `$DATA/e2e/pids`. Its pid is in `instance.json`; quit it with `call quit`.
- Installing on Windows and macOS, and a real AppImage on a desktop, are in `LAPTOP-CHECKS.md` (U21).

# How VoiceFlow is put together

## Processes

```
voiceflow                 The app: tray, talk key, microphone, paste, database, pages (WebView)
  └─ voiceflow stt-worker The speech model, one child process for dictations, meetings and files
```

Speech runs in a child because a graphics driver can crash or hang. The app then kills it, starts another and decodes the take
again from its file. Unloading the model gives all its memory back. They talk over stdin and stdout
(`crates/vf-stt/src/protocol.rs`), and the child's log goes to stderr.

The same program is the command line:

| Command | Does |
|---|---|
| `voiceflow` | Starts the app, or shows its window if it runs |
| `voiceflow ptt start`, `stop`, `toggle`, `cancel` | Works the running app, for desktops where you connect the key yourself |
| `voiceflow doctor --json` | What works on this computer |
| `voiceflow transcribe FILE --format srt --out FILE` | Writes down a sound file, without the app |

## Crates

| Crate | Purpose |
|---|---|
| `vf-core` | Shared types, settings, profiles, and the take machine. No files or network outside `profile` |
| `vf-audio` | Microphone, the sound of a call, level, WAV files |
| `vf-stt` | The speech worker and what watches it, the list of models, downloads |
| `vf-input` | The talk key on each system |
| `vf-output` | Paste keys, clipboard, the window in front |
| `vf-platform` | Finds out what this desktop can do; the text of "This computer" |
| `vf-text` | Rules, learned words, suggestions from corrections |
| `vf-context` | File names of the project in the terminal in front |
| `vf-llm` | The AI services for rewriting and summaries, keys in the keyring |
| `vf-net` | The one network client, and the switch "Stay offline" |
| `vf-store` | The database, its migrations and repair, the copy from version 1 |
| `vf-meetings` | Recording, recovery, the queue of transcripts, export |
| `vf-update` | Which release this copy gets and when, the signed list, the download, putting it in place |
| `vf-bench` | Measures speech models. Not part of the app |
| `voiceflow` (`app/src-tauri`) | Joins them: commands, events, windows, tray |

The pages are in `app/src/dashboard/`, the pill in `app/src/overlay/`. They reach Rust only through `app/src/lib/bindings.ts`,
which is generated from the commands and types.

## One dictation, from key to text

1. `vf-input` reports the key. Every event goes over one channel to the actor in `app/src-tauri/src/take/`, the only caller of the
   take machine `crates/vf-core/src/dictation.rs`. The machine is a pure function of event and time, so tests can run it by the
   thousand. Settings are frozen here for this take.
2. A row and `takes/<uid>.wav` are written before anything is heard. The microphone's last half second comes first, so the first
   word is there.
3. While you talk, sound goes to the file and to the worker. A take longer than 28 seconds is cut at its pauses and decoded while
   you still talk. A shorter one is decoded whole when you stop.
   Beside that the worker looks at the last seconds about twice a second, for the words in the pill (`vf-stt/src/preview.rs`).
   A look comes after all other work, takes a quarter of the time at most, and is stopped when the key comes up. Its words go to
   the pill and nowhere else. The text never depends on them.
4. The key comes up. 80 ms more are recorded, then the worker finishes.
5. `vf-text` applies rules and learned words, `vf-context` writes file names, and `vf-llm` rewrites if that is on. If the rewrite
   fails, the text from before it is used.
6. `vf-output` waits until your fingers are off the keys, checks that the window in front is still the same where the desktop
   says which it is, puts the text on the clipboard, presses the paste keys and puts the old clipboard back.
7. The row gets its one outcome: delivered, kept, empty, cancelled or failed.

## Rules that keep a take from being lost

- A press under 500 ms latches, a longer one is held, and the next press ends either. Under 300 ms leaves nothing behind.
- Every take of 300 ms or more has a row and a file, and ends in exactly one outcome.
- Every wait has a deadline. A worker that does not answer a ping for 3 s, or takes too long to decode, is replaced, and the take
  is decoded once more from its file. A graphics error costs one take on the processor, not the take.
- A take ends by itself after 60 s of silence when held, 5 minutes when latched, and 30 minutes in any case. Then, and when the
  microphone goes away, the disk is full or the app was killed, the text goes to the Dictation page. It is never pasted and never
  put on the clipboard, because nobody is waiting for it there.
- The voice detector only finds pauses. A take in which it hears nobody is decoded all the same.
- A paste that did not work leaves the text on the clipboard, and the pill says which key pastes it. "Pasted" is said only when
  the window itself read the text.
- The sound file is deleted 24 hours after the take, unless it is starred.
- The microphone stays open until 50 takes in a row have shown that closing it would cut off no first word. How that is found out
  is at the top of `crates/vf-audio/src/first_word.rs`.
- A meeting's transcript is saved piece by piece in `recordings/<id>.pieces` and goes on from there after a crash.

## Where data lives

| | Release (`VOICEFLOW_CHANNEL=release` at build time) | Dev (any other build) | Test (`VOICEFLOW_DATA_DIR` set) |
|---|---|---|---|
| Name | VoiceFlow | VoiceFlow Dev | VoiceFlow Test |
| App id | `io.github.infiniv.VoiceFlow` | `io.github.infiniv.VoiceFlow.Dev` | the same with `.e2e_` and a hash of the folder |
| Data folder | `VoiceFlow` | `VoiceFlow-dev` | the folder given |
| Keys of AI services | keyring, `VoiceFlow` | keyring, `VoiceFlow-dev` | `secrets.json` in the folder |
| Start at login | when asked | never | never |
| Looks for updates | once `crates/vf-update/update-key.pub` has a key | never | never, except an `e2e` build with a local server in `VOICEFLOW_UPDATES` |
| Copy from version 1 | when it left a database | only with `VOICEFLOW_V1_DB` | only with `VOICEFLOW_V1_DB` |

The data folder is in `~/.local/share` on Linux, `~/Library/Application Support` on macOS and `%LOCALAPPDATA%` on Windows. Only
`crates/vf-core/src/profile.rs` spells these names out. A dev or test build whose folder touches the release folder or that of
version 1 stops at once.

| In the folder | What |
|---|---|
| `voiceflow.db` | SQLite: settings, dictations, words, meetings. The tables are in `crates/vf-store/src/schema.rs` |
| `takes/`, `recordings/`, `audio/` | Sound of dictations, of meetings, and of dictations copied from version 1 |
| `models/` | Speech models |
| `exports/` | Meetings saved as text, Markdown, SRT or JSON |
| `backups/` | The database before each of the last two upgrades |
| `updates/` | A downloaded release, and `state.json`: when this copy last looked and when its turn comes |
| `logs/` | `voiceflow.log` (1 MB, two older), `speech.log`, `crash.json`. Never dictated words, window titles, device names or keys |

- A database that is newer, damaged or closed to us never stops the start. The app works in `voiceflow-side.db` or a new file,
  keeps the old one, and says so (`crates/vf-store/src/open.rs`).
- Files are deleted only through `vf_core::remove_inside` and `clear_inside`, which refuse anything outside the folder and never
  follow a link.
- A correction becomes a suggestion. Only the user's yes makes it a rule, and a no is remembered.

## Updates

Off today: there is no signing key yet, and the app says so. [packaging/README.md](../packaging/README.md) has the steps.

- The app reads `stable.json`, or `beta.json` for a version with a `-` in it, from the project's GitHub Pages. The version, and the
  address, size and SHA-256 of each file, are signed together. The format is at the top of `crates/vf-update/src/manifest.rs`.
- Each copy draws a number from 0 to 99 once and takes a release when the list's percentage is above it, or when the user presses
  "Check now". The number is never sent. The percentage is not signed on purpose: whoever holds the server can choose how many get
  a real release, and nothing more. An older release than one seen before is refused.
- A request says which version asks, and nothing else about the user. The server sees the internet address.
- Nothing is looked for, downloaded or installed during a dictation or a meeting. A release that is ready goes in on quit.
- The AppImage, Windows and macOS replace themselves. The deb and the rpm show a link. Without the cargo feature `updater`, which is
  on by default, none of this is in the program.

## How the paste keys are pressed on Linux

| Session | In this order |
|---|---|
| X11 | XTest |
| Hyprland, Sway, niri | A virtual keyboard from the compositor, uinput, the program `wtype` |
| GNOME, KDE | uinput if the rule of the deb or rpm is there, else the RemoteDesktop portal after the user agreed |

uinput and the portal press positions of keys, looked up in the keyboard layout the desktop gives every program. GNOME does not say
which of several layouts is on; if they disagree about V, uinput presses nothing and the text stays on the clipboard. GNOME also
does not name every window. Then the result is "sent", never "pasted", and the text stays on the clipboard too.
`paste_methods` in `crates/vf-platform/src/facts.rs` has the order.

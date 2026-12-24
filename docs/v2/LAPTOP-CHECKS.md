# Checks that need the laptop

These need Hyprland, a GPU, a microphone, sound, the tray, the pill on screen, or a real paste. None has passed until its
row says so. Run them from a checkout of `v2-next`.

| Unit | Check | Result |
|---|---|---|
| U1 | **Release binds, sandboxed.** `scripts/check-hypr-binds.sh`. Three PASS lines, exit 0. Nothing shows on screen. | NOT VERIFIED |
| U1 | **Build and install the binds.** Quit VoiceFlow. `pnpm -C app install && pnpm -C app build && CARGO_TARGET_DIR=target/vulkan cargo build -p voiceflow --features custom-protocol,layer-shell,vulkan`, then start `target/vulkan/debug/voiceflow`. Settings, This computer must call the hotkey row degraded and offer new binds. Replace the old VoiceFlow lines in `~/.config/hypr/bindings.lua` with those, run `hyprctl reload`, reopen This computer: the row is ok. | NOT VERIFIED |
| U1 | **Tap, talk, tap.** Focus a terminal running `cat -v`. Tap Ctrl+Super, say a sentence, tap again. The sentence appears, no `^[[`. Repeat 10 times. | NOT VERIFIED |
| U1 | **Hold.** Hold Ctrl+Super, say a sentence, let go. Same result. | NOT VERIFIED |
| U1 | **Slow second press.** Tap, talk, then keep the second press down for about half a second. The text appears after you let go, no `^[[`. | NOT VERIFIED |
| U1 | **Speed.** `grep -rh 'saved: audio_ms' <data dir>/logs \| tail`. `t_paste_ms` is under 400 for a quick tap (it was about 2,150). | NOT VERIFIED |
| U3 | **Talk again during a paste.** Focus `cat -v`. Tap Ctrl+Super, say "first sentence", tap, then hold Ctrl+Super at once, say "second sentence", let go. Both appear, in that order, no `^[[`. Repeat 10 times. | NOT VERIFIED |
| U3 | **Unplug the microphone.** Latch a take on a USB microphone, talk 5 s, pull the plug. The pill says the microphone went away within about 5 s. `sqlite3 <data dir>/voiceflow.db 'select id, outcome from dictations order by id desc limit 1'` shows `MicLost`. Nothing was pasted. Plug it in: the next take records. | NOT VERIFIED |
| U3 | **Muted microphone.** `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 1`, hold the key 3 s, let go. The same query shows `DeadMic`. Set the mute back to 0. | NOT VERIFIED |
| U3 | **Lost release.** Hold the key, talk, and stay silent with the key down for 60 s in a quiet room. The take ends by itself, the text is in history (`Quiet`), nothing is pasted. Repeat with a fan on: room noise must not keep the take alive. | NOT VERIFIED |
| U3 | **Kill it on the GPU build.** Latch a take, talk 8 s, `kill -9 <pid of voiceflow>`, start it again. The pill says a dictation was recovered and the text is in history. The clipboard is unchanged. | NOT VERIFIED |
| U3 | **Reload after 15 idle minutes.** Leave the app 16 minutes; `grep unloading <data dir>/logs/voiceflow.log` has a line. Hold the key and talk at once: no word is missing. | NOT VERIFIED |
| U4 | **Pages in WebKitGTK.** Build as in U1 and start it. Open Dictation, Meetings, Words, Settings, then the model page and This computer from Settings. Compare each with `docs/v2/redo/sky/shots`: the text is Jost (round o, pointed v), the light has soft edges with no bands or grid, no text is cut off. In Settings switch Theme between light and dark and look at all four pages again. | NOT VERIFIED |
| U4 | **Small window.** Make the window as small as it goes (it already draws at 115%). No page scrolls sideways and every button can be reached. | NOT VERIFIED |
| U4 | **Native controls.** In Settings open any list, in both looks. The list text is readable. Press Tab through Settings: a ring shows on every control. | NOT VERIFIED |
| U4 | **Idle cost.** Leave the window open on Dictation for a minute without touching it. In `top`, the VoiceFlow and WebKit processes stay near 0% CPU. | NOT VERIFIED |
| U8 | **The pill on Hyprland.** Build as in U1 and start it. Hold the key in a terminal and talk. The pill is at the screen edge, is round, has no box or black corners around it, and the terminal keeps the focus: `hyprctl activewindow` names it. Compare with `docs/v2/redo/sky/shots/pill-dark.png`. | NOT VERIFIED |
| U8 | **Each outcome.** Say a sentence: a tick, then nothing. Tap the key for a moment: "Nothing heard". `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 1`, hold 3 s: "No sound from" and the microphone's name; set the mute back to 0. Turn on "copy only" in Settings and dictate: "It's copied". Tap, talk 25 s: the time shows, with "Tap" and your key. | NOT VERIFIED |
| U8 | **Paste by hand in a terminal.** In that "It's copied" state press the keys the pill names, in your terminal and in a browser. If the terminal does nothing, note its name: the pill says Ctrl V, and many terminals want Ctrl Shift V. | NOT VERIFIED |
| U8 | **Five minutes.** Tap the key and talk or play a podcast for 5 minutes. The ribbon never stutters. `top -d 10 -p $(pgrep -d, -f 'voiceflow\|WebKitWebProcess')`: note the CPU of the pill's web process. | NOT VERIFIED |
| U8 | **Reload during a take.** In a debug build tap the key, then run `kill -9` on the pill's `WebKitWebProcess`. Note whether the pill comes back. Nothing rebuilds the window today. | NOT VERIFIED |
| U8 | **Tray.** The tray icon changes while recording and back after it. | NOT VERIFIED |
| U22 | **The light in WebKitGTK.** Open Dictation and talk with the key held: the light moves with the voice and rests a few seconds after. Words and Settings stay still. Turn on Reduce motion: nothing moves, in the window or in the pill. | NOT VERIFIED |
| U14 | **A real call.** Build as in U1 and start it. Join a call or play a video, open Meetings, Record a meeting, Start recording, and talk for a minute. The upper light moves with your voice and the lower one with the call. Press Stop and write it down: both sides are in the transcript, You and Them the right way round. | NOT VERIFIED |
| U14 | **Silent call.** Start a recording with nothing playing and wait 61 seconds. The line under the lower light says there is no sound from the call. Play something: the line goes back within a second. | NOT VERIFIED |
| U14 | **The light as a player, in WebKitGTK.** Open that meeting. Press Play, then press the light in the middle: the sound jumps there and the line moves. Drag along it. Press Tab until the light has a ring, then Right and Left: 5 seconds each. Press a time beside a line of the transcript: it plays from there and the line is marked. Pause and Play go on from the same place. | NOT VERIFIED |
| U14 | **Screen reader.** With Orca on, Tab to the light. It says "Position in the recording" and "x of y". During a recording that stops by itself Orca reads the message. | NOT VERIFIED |
| U14 | **Really full disk.** `sudo mount -t tmpfs -o size=4m tmpfs <data dir>/recordings` (the data dir is on This computer), then record. After about a minute the page says the disk is full and what is kept, and the meeting plays. `sudo umount` it after. | NOT VERIFIED |
| U14 | **Stop by itself with the window closed.** The same, but close the window during the recording. Open it again: the message is there. | NOT VERIFIED |
| U14 | **Another microphone.** Pick a microphone in Settings that is not the default. The recording page has the same one picked. Unplug it: the page picks the default. | NOT VERIFIED |

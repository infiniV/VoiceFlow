# Checks that need the laptop

These need Hyprland, a GPU, a microphone, sound, the tray, the pill on screen, or a real paste. None has passed until its
row says so. Run them from a checkout of `v2-next`.

| Unit | Check | Result |
|---|---|---|
| U1 | **Release binds, sandboxed.** `scripts/check-hypr-binds.sh`. Three PASS lines, exit 0. Nothing shows on screen. | NOT VERIFIED |
| U1 | **Build and install the binds.** Quit VoiceFlow. `pnpm -C app install && pnpm -C app build && CARGO_TARGET_DIR=target/vulkan cargo build -p voiceflow --features custom-protocol,layer-shell,vulkan`, then start `target/vulkan/debug/voiceflow`. Settings, This computer must show "Your key" in the warning colour and offer new lines. Replace the old VoiceFlow lines in `~/.config/hypr/bindings.lua` with those, run `hyprctl reload`, reopen This computer: the row is ok. | NOT VERIFIED |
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
| U4 | **Pages in WebKitGTK.** Build as in U1 and start it. Open Dictation, Meetings, Words, Settings, then the model page and This computer from Settings. Compare each with `docs/v2/redo/sky/shots`: the text is Jost (round o, pointed v), the light has soft edges with no bands or grid, no text is cut off. In Settings switch Look between light and dark and look at all four pages again. | NOT VERIFIED |
| U4 | **Small window.** Make the window as small as it goes (it already draws at 115%). No page scrolls sideways and every button can be reached. | NOT VERIFIED |
| U4 | **Native controls.** On Words open the Kind list, in Settings open any list, in both looks. The list text is readable. Press Tab through Settings: a ring shows on every control. | NOT VERIFIED |
| U4 | **Idle cost.** Leave the window open on Dictation for a minute without touching it. In `top`, the VoiceFlow and WebKit processes stay near 0% CPU. | NOT VERIFIED |
| U8 | **The pill on Hyprland.** Build as in U1 and start it. Hold the key in a terminal and talk. The pill is at the screen edge, is round, has no box or black corners around it, and the terminal keeps the focus: `hyprctl activewindow` names it. Compare with `docs/v2/redo/sky/shots/pill-dark.png`. | NOT VERIFIED |
| U8 | **Each outcome.** Say a sentence: a tick, then nothing. Tap the key for a moment: "Nothing heard". `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 1`, hold 3 s: "No sound from" and the microphone's name; set the mute back to 0. Quit, set `output.mode` to `ClipboardOnly` in the stored settings (no control for it any more), start and dictate: "It's copied". Tap, talk 25 s: the time shows, with "Tap" and your key. | NOT VERIFIED |
| U8 | **Paste by hand in a terminal.** In that "It's copied" state press the keys the pill names, in your terminal and in a browser. If the terminal does nothing, note its name: the pill says Ctrl V, and many terminals want Ctrl Shift V. | NOT VERIFIED |
| U8 | **Five minutes.** Tap the key and talk or play a podcast for 5 minutes. The ribbon never stutters. `top -d 10 -p $(pgrep -d, -f 'voiceflow\|WebKitWebProcess')`: note the CPU of the pill's web process. | NOT VERIFIED |
| U8 | **Reload during a take.** In a debug build tap the key, then run `kill -9` on the pill's `WebKitWebProcess`. Note whether the pill comes back. Nothing rebuilds the window today. | NOT VERIFIED |
| U8 | **Tray.** The tray icon changes while recording and back after it. | NOT VERIFIED |
| U22 | **The light in WebKitGTK.** Open Dictation and talk with the key held: the light moves with the voice and rests a few seconds after. Words and Settings stay still. Turn on Reduce motion in the system settings: nothing moves, in the window or in the pill. | NOT VERIFIED |
| U13 | **Settings in WebKitGTK.** Build as in U1 and start it. Open Settings in light and in dark. 13 rows in four groups, then "Rarely needed" closed. Open it, then Speech model and This computer. No text is cut off, no list or button overlaps its label. Make the window as small as it goes and look again. | NOT VERIFIED |
| U13 | **Search.** In Settings press `/`, type `clipboard`: "Apps that need something different" shows without opening anything. Press Esc: all rows are back. Press Ctrl+F: the search box has the focus. | NOT VERIFIED |
| U13 | **Change the talk key.** Settings, Talk, press the key button, press F9. Dictate with F9 held, then with F9 tapped twice. On Hyprland first follow the lines This computer shows. Set the old key back. | NOT VERIFIED |
| U13 | **An old second key.** With a profile that had a hands-free key: Talk names it as "also works", and it still starts and stops a dictation. Remove it: it no longer does. | NOT VERIFIED |
| U13 | **Microphone test.** Press Test beside Microphone and talk: the strip moves with your voice. Press it again: the desktop's microphone indicator goes away. | NOT VERIFIED |
| U13 | **This computer tells the truth.** Each row matches what happens: paste, copy, pill, tray, meeting audio. "Copy details for a bug report" pastes text without your name, paths or keys. | NOT VERIFIED |

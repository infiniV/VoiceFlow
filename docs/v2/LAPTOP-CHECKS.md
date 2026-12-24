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
| U4 | **Native controls.** On Words open the Kind list, in Settings open any list, in both looks. The list text is readable. Press Tab through Settings: a ring shows on every control. | NOT VERIFIED |
| U4 | **Idle cost.** Leave the window open on Dictation for a minute without touching it. In `top`, the VoiceFlow and WebKit processes stay near 0% CPU. | NOT VERIFIED |

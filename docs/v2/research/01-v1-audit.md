# 01 - VoiceFlow v1 audit and v2 requirements

Source: `/home/infiniv/Work/Project/VoiceFlow` @ `f63609a` (v1.6.2, main). Paths below are relative to that repo.
All `file:line` refs checked against current code. "M" = measured on this machine/GitHub, "I" = inferred from code or lockfile.

## 0. Headline findings

1. v1 is three runtimes glued together: Python (faster-whisper/CTranslate2) + Qt WebEngine (a full Chromium) + React served over a local HTTP RPC. Most field bugs come from the seams (renderer throttling, cross-thread RPC wedges, bundled-lib leaks into subprocesses), not from the features.
2. Linux artifacts are 868 MiB (AppImage) / 925 MiB (tar.gz) (M). About 580 MB of that is the `nvidia-cublas-cu12` wheel shipped to every Linux user, GPU or not (I, uv.lock wheel size).
3. Several v1 settings and code paths are dead or broken. v2 should not carry them over: `auto_start` (no OS autostart is ever registered), the `recordings_auto_transcribe` and `recordings_auto_summarize` toggles (rejected by the RPC signature, see 1c), the unused `recordings_mic_device` and `recordings_loopback_device` keys, and the 60 s max-recording timer, which is never started.
4. The dashboard can't be resized smaller (#31, #39). The cause is `main.py:796`, which sets the window's *minimum* size to 80% of the screen.
5. Wayland support only works properly on Hyprland. The popup is placed with `hyprctl`, and on KDE and GNOME it lands wherever the compositor puts it (`services/hyprland.py:13-16` TODO). Hotkeys need the user in the `input` group (evdev). The user in #19 pushed for the GlobalShortcuts portal instead.
6. macOS is effectively broken. Hotkeys use the `keyboard` lib, which needs root on macOS, and paste always sends Ctrl+V (`clipboard.py:110`), never Cmd+V.

---

## 1. Feature inventory

### 1a. Core features

| Feature | v1 location | Verdict | Reason |
|---|---|---|---|
| Hold-to-talk dictation | `app_controller.py:170-210`, `services/dictation.py:65-116` | keep | Core promise |
| Toggle-mode hotkey | `services/hotkey.py:280-303` | keep | Issue #3, used for long dictation |
| Manual record button (dashboard) | `app_controller.py:342-354`, `HomePage.tsx:113` | keep | Fallback when the hotkey is broken (#19) |
| Popup stop button RPC `stop_recording` | `server.py:260`, `app_controller.py:337` | cut | No UI calls it |
| evdev hotkeys (Linux) | `hotkey.py:113-175, 419-522` | rework | Needs `input` group. Add GlobalShortcuts portal first, evdev as fallback |
| `keyboard` lib hotkeys (Win) | `hotkey.py:347-415` | rework | Hold can get stuck after a missed key-up (PR #36). Win-key combos fail on Win11 (#38) |
| Modifier-only combos (Ctrl+Win) | `hotkey.py:60-99` | keep | Default binding. Validate per-OS (Win key reserved on Windows) |
| Hotkey normalize/validate/conflict | `hotkey.py:16-107`, `server.py:115-155` | keep | Cheap, useful |
| Hotkey availability banner | `hotkey.py:425-447`, `HotkeyStatusBanner.tsx` | keep | Tells the user why hotkeys are silent |
| 60 s max recording timer | `hotkey.py:306-325` | cut (dead) | `_start_max_timer` is never called. If v2 wants a cap, make it explicit |
| Paste: clipboard + Ctrl+V | `clipboard.py:90-136` | rework | Ctrl+V can fail to reach Notepad (PR #36). Needs Cmd+V on mac. Restore the previous clipboard |
| Paste: direct type via wtype/dotool/ydotool | `clipboard.py:70-88, 112-127` | rework | Suspected cause of the stray Enter (#37, dotool line protocol). Add a mode setting and escape newlines |
| Prepend space | `dictation.py:92-94` | keep | Issue #8 |
| Copy to clipboard RPC | `server.py:253` | keep | History copy |
| Popup overlay (idle bar / rec pill / processing / meeting pill) | `pages/Popup.tsx`, `main.py:307-492` | rework | Keep the look. Rebuild as a native overlay (layer-shell or platform overlay), not a WebEngine window |
| Popup follows active monitor | `main.py:329-361, 503-510` | keep | Multi-monitor fix |
| Show/hide popup setting | `main.py:662-676`, `server.py:108-110` | keep | |
| Model label in pill (polls settings every 10 s) | `Popup.tsx:37-108` | rework | Push model changes instead of polling |
| Amplitude meter (RMS*10) | `audio.py:194-201`, `Popup.tsx:219-240` | keep | Signature motion |
| Whisper transcription (faster-whisper, beam 5, VAD) | `services/transcription.py:113-178` | rework | Keep the behaviour. Engine choice is for v2 research (whisper.cpp / CT2 / ONNX) |
| CUDA auto-detect + CPU fallback | `transcription.py:44-97, 150-170`, `services/gpu.py:326-376` | keep | float16 on CUDA, int8 on CPU |
| cuDNN/cuBLAS Windows downloader | `services/cudnn_downloader.py:40-48`, `server.py:178-224` | rework | Downloads ~1 GB of DLLs from NVIDIA. Only needed because of the CT2 runtime |
| Linux nvidia pip lib preload | `main.py:7-29`, `gpu.py:36-91` | cut | Duplicated twice, and drags cuBLAS into every Linux bundle |
| Model catalog (16 models) | `services/model_catalog.py:17-61` | keep | Re-declared in `src/lib/constants.ts` and `Popup.tsx:39-61`. v2 needs one source |
| Model download (progress/speed/ETA/cancel/resume) | `services/model_manager.py:217-555` | keep | PR #47 (open) fixes partial-cache false "cached" |
| Per-model delete / clear cache / open cache dir | `model_manager.py:557-683`, `server.py:425-495` | keep | Issue #26 |
| Model recovery modal on missing model | `App.tsx:63-75`, `ModelRecoveryModal.tsx` | keep | |
| History list/search/delete/copy | `services/database.py:233-319`, `HistoryPage.tsx` | keep | |
| History audio attachment (opt-in) | `dictation.py:101-159`, `app_controller.py:429-454` | keep | Base64-over-RPC playback is heavy. Stream the file instead |
| Stats (count, words, chars, streak) | `database.py:343-425`, `StatsHeader.tsx` | keep | Cheap SQL |
| Retention auto-purge on startup | `app_controller.py:147`, `database.py:320-341` | keep | |
| Theme dark/light/system | `App.tsx:21-37` | keep | |
| Launch at login | `settings.py:49` (only), UI `SettingsTab.tsx:392` | rework | Stored, never applied (only the Windows installer task `voiceflow.iss:55,81`). Implement for real |
| Onboarding mic test (record+transcribe, no paste) | `app_controller.py:363-396` | keep | |
| GPU info + device validation | `app_controller.py:276-299` | keep | |
| Open data folder / external URL with env scrub | `app_controller.py:398-414`, `server.py:313-358` | keep | Behaviour only. The env scrub exists because of PyInstaller |
| Reset all data | `database.py:377-399`, `server.py:369` | keep | Should also clear recordings and secrets (it does not today) |
| Custom title bar (`TitleBar.tsx`, `window_*` RPCs) | `server.py:379-407` | cut | Component not imported anywhere |
| Windows mutex single-instance | `main.py:158-205` | keep | Behaviour only. Needs an equivalent on Linux/mac |
| Tray: Open / Stop recording / Settings / Quit, double-click opens | `main.py:295-304` | keep | "Settings" item doesn't navigate to settings, so it is the same as Open |
| Close window hides to tray | `main.py:220, 778-782` | keep | |
| Domain logging w/ 100 MB rotation | `services/logger.py:1-10, 208-232` | keep | Lower the cap |
| Version bump script (5 files) | `scripts/version.mjs` | rework | Fewer version files in v2 |

### 1b. Meeting Mode

| Feature | v1 location | Verdict | Reason |
|---|---|---|---|
| Mic + loopback capture, stereo L=mic R=loop | `recording/recorder.py`, ADR 0001 | keep | Free speaker attribution |
| Pause/resume with silence fill | `recorder.py:1-13` | keep | |
| Stereo starvation padding (0.15 s) | `recorder.py:31-36, 344-360` | keep | Keeps channels aligned when parec stalls |
| Linux loopback via `pactl`/`parec` subprocess | `loopback_pulse.py:17-101`, `audio_source.py:234-300` | rework | Use native PipeWire/Pulse capture, not a subprocess with sentinel ids (`PULSE_ID_BASE=1_000_000`) |
| Windows WASAPI loopback, native channel count | `audio_source.py:120-170`, `loopback_windows.py` | keep | Behaviour only |
| Source picker + live preview meters | `controller.py:267-313, 433-458`, `useAudioSourcePreview.ts` | keep | |
| 4 Hz `meeting-state` push to popup + dashboard | `controller.py:255-370`, `main.py:529-565` | keep | Push instead of poll. Polling cost 34% CPU (`MeetingRecorderContext.tsx:9-10`) |
| Crash recovery of unfinished recordings | `recording/recovery.py`, `app_controller.py:108-116` | keep | |
| Serial transcribe queue + cancel + progress | `controller.py:166-216, 776-842` | keep | Progress events are dropped by the bridge (`main.py:691-695`). The UI polls every 1.5 s instead |
| Re-transcribe with model/device/language override | `server.py:600-617`, `RetranscribeDialog.tsx` | keep | |
| Import audio file | `controller.py:574-607`, `MeetingImportDialog.tsx` | keep | |
| Export TXT/MD/JSON/SRT | `recording/export.py` | keep | |
| LLM summary, map-reduce ~10k-char chunks, streaming | `recording/summary.py:4-117`, `llm.py:21-130` | keep (later) | OpenAI-compatible only |
| LLM presets openai/groq/openrouter/ollama/custom | `settings.py:30`, `LLMSettingsSection.tsx:24-66` | keep (later) | |
| Auto-title from transcript | `recording/title.py`, `controller.py:844-891` | keep (later) | Needs an LLM. Defaults to on, but silently no-ops without one |
| API keys in OS keyring, 0600 JSON fallback | `recording/secrets.py:1-100` | keep | |
| Playback via `voiceflow://` scheme with Range | `main.py:55-68, 244-249`, `audio_scheme_handler.py` | rework | CLAUDE.md says `audio://`. The code uses `voiceflow://`. Any v2 webview needs an equivalent |
| Tray "Stop active recording" fallback | `main.py:278-291` | keep | Exists because the renderer froze. Keep the item for convenience |
| Tags / notes columns | `database.py:91-92` | cut (UI) | No UI writes them. Migrate the data anyway |
| `recordings_cancel_transcribe/summarize` RPC | `server.py:620-645` | keep | Backend exists, the UI never calls them. Wire it up |

### 1c. Settings keys (`services/settings.py:44-74`, stored as TEXT in `settings`)

| Key (RPC camelCase) | Default | Verdict | Note |
|---|---|---|---|
| language (`language`) | `auto` | keep | 18 codes offered (`settings.py:8-12`). Whisper supports 99 |
| model | `tiny` | keep | |
| device | `auto` | keep | auto/cpu/cuda |
| auto_start (`autoStart`) | `true` | rework | Never applied. In v2 the default should be what is actually registered |
| retention | `-1` | keep | 7/30/90/-1 days |
| theme | `dark` | keep | |
| onboarding_complete | `false` | keep | |
| microphone | `-1` | rework | PortAudio *index*, which changes across reboots and hotplug. Store a device name or ID |
| save_audio_to_history | `false` | keep | |
| show_popup | `true` | keep | |
| hold_hotkey | `ctrl+win` | keep | |
| hold_hotkey_enabled | `true` | keep | |
| toggle_hotkey | `ctrl+shift+win` | keep | |
| toggle_hotkey_enabled | `false` | keep | |
| prepend_space | `false` | keep | |
| recordings_mic_device | `None` | cut | Declared, never read or written |
| recordings_loopback_device | `None` | cut | Same |
| recordings_auto_transcribe | `true` | keep (fix) | Not in `RPC_SETTINGS_FIELDS` or the `update_settings` signature (`server.py:56-75`). The UI toggle (`MeetingsSettingsSection.tsx:19-55`) sends an unknown kwarg and should fail (I, not run). The DB on this machine has no row for it (M) |
| recordings_auto_summarize | `false` | keep (fix) | Same bug |
| recordings_auto_rename_title | `true` | keep | |
| llm_preset | `ollama` | keep | |
| llm_endpoint | `http://localhost:11434/v1` | keep | |
| llm_model | `llama3.2` | keep | |
| llm_prompt_template | `DEFAULT_LLM_PROMPT` (`settings.py:32-41`) | keep | Store only if the user changed it |
| (not a setting) API key | keyring `VoiceFlow` / `llm:<preset>` | keep | Fallback file is `~/.VoiceFlow/secrets.json` |

### 1d. RPC methods (`server.py`, 61 total)

| Group | Methods | Verdict |
|---|---|---|
| Settings | `get_settings`, `update_settings`, `get_options`, `validate_hotkey` | keep (v2 IPC shape TBD) |
| GPU/CUDA | `get_gpu_info`, `validate_device`, `get_cudnn_download_info` (unused by UI), `download_cudnn`, `get_cudnn_download_progress`, `clear_cuda_libs` | rework (depends on engine) |
| History | `get_history`, `get_history_audio`, `get_stats`, `delete_history`, `copy_to_clipboard` | keep |
| Dictation | `stop_recording` (unused), `start_test_recording`, `stop_test_recording`, `manual_toggle_recording`, `get_recording_state`, `get_hotkey_status` | keep, minus `stop_recording` |
| App | `open_data_folder`, `open_external_url`, `set_popup_enabled` (unused), `reset_all_data` | keep, minus unused |
| Window | `window_minimize`, `window_toggle_maximize`, `window_close` | cut (only the dead `TitleBar.tsx` uses them) |
| Models | `get_model_info`, `get_model_cache_dir`, `open_model_cache_dir`, `start_model_download`, `cancel_model_download`, `get_download_status`, `clear_model_cache`, `delete_model` | keep |
| Recorder | `recordings_list_audio_sources`, `recordings_start`, `recordings_pause`, `recordings_resume`, `recordings_stop`, `recordings_get_recorder_state`, `recordings_preview_start/stop/state` | keep |
| Library | `recordings_list`, `recordings_get`, `recordings_update`, `recordings_delete`, `recordings_import_file`, `recordings_export` | keep |
| Jobs | `recordings_transcribe` (UI unused), `recordings_retranscribe`, `recordings_cancel_transcribe`, `recordings_list_cached_models`, `recordings_summarize`, `recordings_cancel_summarize` | keep |
| LLM | `llm_get_config`, `llm_set_config`, `llm_test_connection`, `llm_list_models` | keep (later) |

Backend to UI events: `popup-state`, `amplitude`, `meeting-state`, `download-progress`, `download-complete` (consumed). `recording-transcribe-progress`, `recording-*-complete` and `recording-summarize-progress` are emitted but dropped by `UiEventBridge` (`services/ui_event_bridge.py:181-184`, no handler registered in `main.py:687-695`).

### 1e. UI pages and onboarding

| Surface | File | Verdict |
|---|---|---|
| Popup `#/popup` | `pages/Popup.tsx` | rework as a native overlay, keep the visuals |
| Dashboard shell + sidebar (Home, History, Meetings, Settings) | `pages/Dashboard.tsx`, `components/Sidebar.tsx` | keep |
| Home: hero, stats, manual record, recent history | `components/HomePage.tsx`, `StatsHeader.tsx` | keep, slimmer |
| History | `components/HistoryPage.tsx` | keep |
| Meetings list / record / detail | `components/meetings/MeetingsListPage.tsx`, `MeetingRecorderPage.tsx`, `MeetingDetailPage.tsx` | keep |
| Settings: Transcription, Behavior, Meetings, AI summary, Appearance, Data, Reset | `components/SettingsTab.tsx` (1395 lines) | keep sections, split the file |
| Onboarding step 1 Welcome | `pages/onboarding/StepWelcome.tsx` | keep |
| Step 2 Audio (mic pick + live meter + test transcribe) | `StepAudio.tsx` | keep |
| Step 3 Hardware (device, cuDNN download) | `StepHardware.tsx` | rework (hide when there is no NVIDIA GPU) |
| Step 4 Model + language | `StepModel.tsx` | keep |
| Step 5 Download | `Onboarding.tsx:57-61`, `ModelDownloadProgress.tsx` | keep |
| Step 6 Theme + launch at login | `StepTheme.tsx` | keep (make autostart real) |
| Step 7 Final (shows hotkey per OS) | `StepFinal.tsx` | keep. Add a hotkey test and, on Linux, a permission/portal check |

---

## 2. v2 requirements (testable). Tag: **[M]** must-have for v2.0.0, **[L]** later

Numbers marked (target) are proposals for the lead to confirm. The v1 baseline is in parentheses where measured.

### 2.1 Dictation loop
- R1 **[M]** Holding the hold hotkey starts capture within 50 ms (target) of key-down, and the first 200 ms of speech is not lost. Test: press, then speak a word immediately; the word appears. (v1 opens the PortAudio stream on press, `audio.py:203-244`.)
- R2 **[M]** Releasing after a 5 s utterance pastes the text within 1.0 s on a 4-core CPU with the default model, and within 0.5 s on CUDA (targets). (v1 on this machine: median ≤1 s, p90 ≤1 s, max 3 s, n=56, 1 s log resolution, tiny on CUDA, M.)
- R3 **[M]** Silence or an empty result pastes nothing and writes no history row (v1 `dictation.py:88-90`).
- R4 **[M]** If the model is still loading, dictation waits up to 30 s and then shows an error in the overlay instead of hanging. (v1 hangs reported in #7.)
- R5 **[M]** 100 consecutive dictations show no RSS growth above 50 MB and no stuck "processing" state (#7).
- R6 **[M]** A transcription error returns the overlay to idle within 1 s and keeps the hotkey armed.
- R7 **[M]** Language setting `auto` or a fixed code is honoured. Output has no leading or trailing whitespace unless `prepend_space` is on.
- R8 **[L]** Optional explicit max-length cap (v1's 60 s timer was dead code).

### 2.2 Hotkeys
- R9 **[M]** Hold and toggle modes, each enable-able, defaults `ctrl+win` (hold) and `ctrl+shift+win` (toggle, off).
- R10 **[M]** Modifier-only combos work on Linux and Windows. A missed key-up can't leave hold mode stuck: the next press re-arms it, or a watchdog checks the physical key state (PR #36).
- R11 **[M]** On Wayland, hotkeys work without adding the user to the `input` group on KDE and GNOME, via the `org.freedesktop.portal.GlobalShortcuts` portal (#19). evdev stays as an opt-in fallback for Hyprland/Sway/X11.
- R12 **[M]** If no hotkey backend is available, the dashboard shows a banner with the exact fix and the manual record button still works.
- R13 **[M]** Settings rejects duplicate hold/toggle bindings and, on Windows, warns on Win-key combos (#38).
- R14 **[M]** A CLI or IPC trigger (`voiceflow toggle` / `start` / `stop`) lets compositor keybinds drive dictation (from the unmerged `feat/linux-support` branch design).
- R15 **[L]** Keyboards hot-plugged after startup are picked up. v1 evdev enumerates only at start (`hotkey.py:425`).

### 2.3 Paste
- R16 **[M]** Text lands at the cursor in a native text field, a browser textarea, a terminal and an Electron chat app on each OS (Windows: Notepad; Linux: GNOME Text Editor, Kate, Alacritty/Kitty, Discord; mac: TextEdit). Test matrix in CI notes.
- R17 **[M]** Paste never sends Enter or a newline unless the transcript ends with one. Test: dictate in Discord, no message is sent (#37).
- R18 **[M]** macOS uses Cmd+V. Windows/Linux use Ctrl+V, with a per-user option for Ctrl+Shift+V or direct typing in terminals.
- R19 **[M]** Wayland paste works with whichever of `wtype`, `ydotool` or `dotool` is installed, or via the RemoteDesktop portal. Missing tools are reported in the UI, not just in the log.
- R20 **[M]** After paste the transcript stays on the clipboard (v1 behaviour). **[L]** option to restore the previous clipboard.

### 2.4 Overlay / popup
- R21 **[M]** The overlay never takes focus. Typing focus stays in the target app through record, process and paste.
- R22 **[M]** The overlay sits bottom-centre, 100 px above the bottom edge of the monitor under the cursor, on X11, Windows, mac, Hyprland, Sway, KDE Wayland and GNOME Wayland (layer-shell where available, GNOME fallback documented).
- R23 **[M]** States: idle (32x4 bar, can be hidden), recording (pill + 5-bar amplitude), processing (spinner + dots), meeting-recording, meeting-paused, error. State change in under 16 ms (target), animation 180-220 ms.
- R24 **[M]** The overlay adds under 1% CPU while idle and under 30 MB RSS (targets). (v1 is a second Chromium renderer, I.)
- R25 **[M]** `show_popup=false` keeps the overlay hidden in every state (v1 `main.py:371`).
- R26 **[M]** Respects `prefers-reduced-motion` (v1 `Popup.tsx:73-75`).

### 2.5 Model management
- R27 **[M]** The model list comes from a single catalog shared by backend and UI (v1 has three copies).
- R28 **[M]** Download shows percent, speed and ETA at no more than 10 Hz, can be cancelled, resumes after a cancel or crash, and only reports "cached" when weights + config + tokenizer exist (PR #47).
- R29 **[M]** Delete one model, clear all, open the cache dir, and show the cache path in Settings (#19, #26).
- R30 **[M]** At startup, a missing active model opens a recovery dialog (re-download or pick another).
- R31 **[M]** v1 users' already-downloaded models are reused without re-download if v2 keeps the same model format. Otherwise, show disk usage and offer cleanup.
- R32 **[M]** GPU auto-detect with CPU fallback. On CUDA failure during transcription, fall back to CPU and notify (v1 `transcription.py:150-168`). No GPU runtime is downloaded unless an NVIDIA GPU is present.
- R33 **[L]** Alternative engines (SenseVoice #27/#28, Parakeet, VibeVoice #45) and NPU (#44).

### 2.6 Meeting mode
- R34 **[M]** Start with mic, loopback or both. Two sources produce a stereo 16 kHz PCM16 WAV (L=mic, R=loopback), one source produces mono (ADR 0001).
- R35 **[M]** A 2 h recording with pause/resume has `duration_ms` within 1 s of wall clock minus pauses, and the channels stay aligned within 50 ms.
- R36 **[M]** The timer and meters on the dashboard and overlay keep updating while the window is unfocused or occluded for 2 h (v1 needed Chromium flag hacks, `main.py:104-121`).
- R37 **[M]** Killing the app mid-recording, then restarting, recovers the WAV and queues transcription (v1 `recovery.py`).
- R38 **[M]** Linux loopback lists PipeWire/Pulse monitor sources and records them without `parec` installed (target).
- R39 **[M]** Windows loopback opens at the device's native channel count and downmixes (v1 fixes `96b0b73`, `13d45be`).
- R40 **[M]** Transcription runs in the background, one job at a time, with live progress events and cancel. The UI never polls faster than 1 Hz.
- R41 **[M]** Re-transcribe with a model/device/language override. Import WAV/MP3/M4A. Export TXT, MD, SRT, JSON.
- R42 **[M]** Playback with seek, and clicking a transcript segment jumps to its timestamp.
- R43 **[M]** "Cannot start a recording" names the failing source and the reason (#43).
- R44 **[L]** LLM summary (map-reduce, streaming), auto-title, presets, keyring-stored keys. No network call happens unless the user configured an endpoint.
- R45 **[L]** Per-channel speaker labels (You / Them) from the stereo layout.

### 2.7 History
- R46 **[M]** Every successful dictation writes a row with text, char/word count and local ISO timestamp. Search by substring returns in under 100 ms on 50k rows (target).
- R47 **[M]** Copy, delete (also deletes the attached audio file), and optional audio attachment with playback.
- R48 **[M]** Retention 7/30/90/forever is applied at startup and daily.
- R49 **[M]** Stats: total dictations, words, characters, day streak.

### 2.8 Settings
- R50 **[M]** Every visible toggle round-trips: change it, restart the app, and the value persists. One automated test per setting (v1 meetings toggles failed this).
- R51 **[M]** Changing model or device reloads the model in the background without blocking dictation on the old model.
- R52 **[M]** Microphone selection survives reboot and device re-enumeration (stored by stable ID or name, not index).
- R53 **[M]** Data section shows the paths: data dir, model cache, recordings.
- R54 **[M]** Reset wipes settings, history, history audio, recordings, exports and secrets after a typed confirmation, then returns to onboarding without a restart.

### 2.9 Onboarding
- R55 **[M]** First launch goes Welcome → Mic (live meter + test transcription) → Model (+ hardware only if a GPU is detected) → Download → Hotkey (press-to-test) → Done. A fresh user reaches the first successful paste in under 3 min on a 50 Mbit link with `base` (target).
- R56 **[M]** The hotkey is inert during onboarding (v1 `app_controller.py:172-175`) except on the explicit test step.
- R57 **[M]** On Linux the hotkey step checks portal/evdev/paste-tool availability and shows the exact remediation.

### 2.10 Tray
- R58 **[M]** Tray icon with Open dashboard, Start/Stop dictation, Stop meeting recording (only while recording), Settings (opens the Settings route), Quit. Double-click opens the dashboard.
- R59 **[M]** Closing the dashboard (X, Ctrl+W) hides it. Only Quit exits, and Quit stops any active recording cleanly (v1 `main.py:220, 778-782`, `app_controller.py:149-168`).
- R60 **[M]** The icon reflects state (idle/recording/meeting). Works on KDE, GNOME (with the AppIndicator extension, otherwise a documented fallback), Hyprland/Waybar SNI, Windows and mac.

### 2.11 Platform, packaging, weight
- R61 **[M]** Linux: one artifact runs on Ubuntu 22.04+, Debian 12+, Fedora 39+, Arch, openSUSE TW on X11 and Wayland (GNOME, KDE, Hyprland, Sway) with no glibc errors (#15).
- R62 **[M]** Linux CPU artifact ≤ 120 MB download (target, v1 868 MiB M). GPU support is a separate opt-in download.
- R63 **[M]** Cold start to tray-ready ≤ 1.5 s, excluding model load (target). Model load for `base` on CPU ≤ 3 s (v1 median 2 s for tiny/CUDA, max 161 s, M from log).
- R64 **[M]** Idle RSS (tray + model `base` loaded, window closed) ≤ 250 MB (target).
- R65 **[M]** Dashboard window resizable down to 900x600, default ≤ 1280x800, state persisted (#31/#39).
- R66 **[M]** Single instance on all OSes. A second launch focuses the existing window.
- R67 **[M]** Works fully offline after the model download. Zero network requests at runtime unless the user configured an LLM or started a download (v1 loads Google Fonts/Fontshare from `index.html:16-19`).
- R68 **[M]** Launch at login actually registers: XDG autostart `.desktop`, Windows Run key, macOS LaunchAgent/SMAppService.
- R69 **[L]** macOS first-class support (accessibility permission flow, Cmd+V, notarized build).
- R70 **[L]** UI localization (#46).

---

## 3. Data to migrate from v1

### 3a. Locations (M on this machine unless noted)

| Item | Path | Measured |
|---|---|---|
| Data root | `~/.VoiceFlow/` (Windows `%USERPROFILE%\.VoiceFlow`) | exists |
| SQLite DB | `~/.VoiceFlow/VoiceFlow.db` (journal_mode=delete, user_version=0) | 1.5 MB. Rows: settings 15, history 5, recordings 46, recording_segments 11,007 |
| DB backups | `~/.VoiceFlow/VoiceFlow.db.bak-<epoch>` | 2 files (origin not in current code) |
| History audio | `~/.VoiceFlow/audio/history_<id>.wav` (mono 16 kHz PCM16) | 0 files |
| Recordings | `~/.VoiceFlow/recordings/<id>_<slug≤40>.wav` (imports keep their extension) | 46 WAVs, 2.7 GB |
| Exports | `~/.VoiceFlow/exports/<slug≤60>_<id>.<txt,md,json,srt>` | 0 files |
| Log | `~/.VoiceFlow/VoiceFlow.log` (+`.log.1`), 100 MB rotation | 5.5 MB, 41,861 lines |
| CUDA DLLs (Win) | `%USERPROFILE%\.VoiceFlow\cuda\` | n/a on Linux |
| Secrets fallback | `~/.VoiceFlow/secrets.json` (0600) | absent (keyring used) |
| Keyring | service `VoiceFlow`, user `llm:<preset>` | not inspected |
| Stray legacy | `~/.VoiceFlow/state.json`, `voiceflow.sock` (from the unmerged `feat/linux-support` Waybar/CLI work, Feb 2026) | present |
| Model cache | HF hub cache `~/.cache/huggingface/hub/models--Systran--faster-whisper-<name>` / `models--mobiuslabsgmbh--faster-whisper-large-v3-turbo` (honours `HF_HOME`/`HF_HUB_CACHE`) | no whisper models cached on this machine |

### 3b. Schema (from `services/database.py:36-126`, confirmed with `sqlite3 -readonly .schema`)

```
settings(key TEXT PK, value TEXT NOT NULL)            -- bools "true"/"false", ints as text
history(id INTEGER PK AUTOINC, text, char_count, word_count, created_at TEXT(ISO local, no tz),
        audio_relpath, audio_duration_ms, audio_size_bytes, audio_mime)
recordings(id INTEGER PK AUTOINC, title, audio_relpath, audio_duration_ms, audio_size_bytes,
        audio_sample_rate, audio_channels, sources TEXT(json '[]'), language, transcript,
        transcript_status DEFAULT 'pending', transcript_progress REAL, transcript_error,
        summary, summary_provider, summary_status DEFAULT 'idle', summary_progress REAL,
        summary_error, tags TEXT(json '[]'), notes, recorder_state, created_at, updated_at,
        transcript_model)                               -- index on created_at DESC
recording_segments(id PK, recording_id FK->recordings ON DELETE CASCADE, start_ms, end_ms, text)
```
There is no schema version (`user_version=0`). Migrations are ad-hoc `ALTER TABLE ADD COLUMN` (`database.py:103-146`).

### 3c. Migration rules (proposed)

| Item | Rule |
|---|---|
| Whole DB | On first v2 launch, if `~/.VoiceFlow/VoiceFlow.db` exists and the v2 store doesn't: open v1 read-only, copy into the v2 schema in one transaction, set `user_version`, and keep the v1 file untouched. Write a `migrated_from_v1` marker. If v2 keeps SQLite at the same path, take a `.bak-v1` copy first, then migrate in place with `user_version=2` |
| history | Copy all columns 1:1. Store `created_at` as-is and treat it as local time. Rewrite `audio_relpath` only if the v2 data dir changes |
| recordings + segments | Copy 1:1, keeping IDs (WAV filenames embed the id). Rows with non-NULL `recorder_state` go through v2 recovery. `transcript_status in ('transcribing','pending')` becomes `pending`. `summary_status='summarizing'` becomes `idle` |
| tags / notes | Copy even though v1 has no UI for them |
| Audio files | Leave in place under `~/.VoiceFlow/recordings` and `audio/` and reference them by relpath. Do not copy 2.7 GB. If v2 moves to an XDG dir, move with `rename()` on the same filesystem and fall back to referencing the old path |
| settings: language, model, device, theme, retention, show_popup, save_audio_to_history, prepend_space, hold/toggle hotkeys + enabled, onboarding_complete, recordings_auto_rename_title, llm_* | Copy, parsing `"true"/"false"` and ints. Normalize hotkeys through the v2 normalizer. Drop any that fail validation and reset to the default |
| model | Keep the name if it is in the v2 catalog. Otherwise map to the nearest (e.g. `distil-*` to `small.en`) and flag it in the UI |
| microphone | Index is meaningless across stacks. If `-1`, keep the default. Otherwise reset to the system default and show a one-time "re-pick your mic" hint |
| auto_start | Do not trust it (never applied). Ask once in v2, or apply the value only if the OS autostart entry already exists |
| recordings_auto_transcribe / auto_summarize | Rows are probably absent (the toggle was broken). Use the v2 defaults |
| recordings_mic_device / loopback_device | Drop |
| llm_prompt_template | Copy only if it differs from v1 `DEFAULT_LLM_PROMPT` |
| API keys | Read keyring `VoiceFlow`/`llm:<preset>` or `secrets.json`, and re-store under the v2 service name if it differs. Never log them |
| onboarding_complete=true | Skip onboarding, but run the v2 hotkey/paste/permission check once |
| Model cache | If v2 still uses CT2 faster-whisper models, point at the existing HF cache (zero re-download). If v2 switches format (e.g. ggml), list v1 HF cache dirs with sizes and offer to delete them |
| Windows `~/.VoiceFlow/cuda` | Reuse if v2 still needs cuDNN 9 / cuBLAS 12. Otherwise offer deletion |
| Logs, `state.json`, `voiceflow.sock`, `.bak-*` | Do not migrate. Leave them alone |

---

## 4. Weight baseline

| Metric | Value | Kind |
|---|---|---|
| Linux AppImage v1.6.2 | 868 MiB | M (GitHub release) |
| Linux tar.gz v1.6.2 | 925 MiB | M |
| Windows installer v1.6.2 | 146 MiB | M |
| Download counts v1.6.0 (exe / AppImage / tar.gz) | 382 / 134 / 24 | M |
| `build/` (PyInstaller work dir) | 42 MB | M |
| `squashfs-root/` | 0 B (empty dir) | M |
| `dist-front/` | 1.5 MB: JS 850 KB single chunk, CSS 140 KB, logos 404 KB | M |
| `dist/`, `.venv/`, `node_modules/` | not present in the tree | M |
| Python packages in `uv.lock` | 109 (12 direct deps in `pyproject.toml`) | M |
| Sum of linux x86_64 wheel sizes (all lock entries, compressed) | ~1.13 GB | I (uv.lock `size` fields) |
| npm deps | 55 deps + 14 devDeps, 641 packages in `pnpm-lock.yaml` | M |
| shadcn/ui components | 53 files, about 15 imported by app code | M |
| Unused npm deps | `p5`, `@types/p5`, `zod`, `date-fns` (0 imports). `recharts`, `react-day-picker`, `embla-carousel-react`, `input-otp`, `vaul`, `cmdk`, `react-hook-form`, `react-resizable-panels` are only referenced from unused shadcn files | M (grep) |
| Release-to-paste latency (tiny, CUDA fp16) | median ≤1 s, p90 ≤1 s, max 3 s (n=56, 1 s resolution) | M (log) |
| Model load time (tiny, CUDA) | median 2 s, max 161 s (n=350, includes first-download sessions) | M (log) |
| Idle RSS | not measured (app not running). Expect 400-700 MB with QtWebEngine + Python + CT2 | I |

Heaviest Python wheels (linux x86_64, compressed, I from uv.lock):

| Package | Wheel | Why it is there |
|---|---|---|
| nvidia-cublas-cu12 12.9 | 581 MB | Linux CUDA for CT2, bundled via `--collect-all=nvidia` (`src-pyloid/build/build.py:48-51`) |
| pyside6-addons 6.9.2 | 167 MB | Qt WebEngine (Chromium) |
| pyside6-essentials 6.9.2 | 97 MB | Qt core/gui |
| nvidia-cuda-nvrtc-cu12 | 90 MB | transitive of cublas |
| ctranslate2 4.7.1 | 39 MB | Whisper runtime |
| av (PyAV) 17.0.1 | 36 MB | faster-whisper audio decode (needs its own libasound) |
| onnxruntime 1.24/1.25 | 17-18 MB | faster-whisper Silero VAD |
| numpy 2.x | 16.6 MB | everywhere |
| tokenizers / hf-xet / huggingface-hub | 3.3 / 4.2 / 0.6 MB | model download |

Declared but unused Python dep: `pynput` (`pyproject.toml:23`, no imports) (M).

---

## 5. Platform hacks in v1 (every one is a v2 design input)

| # | Hack | file:line | Problem it solves | v2 note |
|---|---|---|---|---|
| H1 | Hyprland `windowrulev2` float/pin/nofocus/noborder/move for title `Recording` | `services/hyprland.py:30-72`, called `main.py:33-38` | Wayland clients can't position toplevels | Use layer-shell so no compositor-specific rules are needed |
| H2 | `hyprctl dispatch movewindowpixel/resizewindowpixel` on every state change | `hyprland.py:75-97`, `main.py:399-404, 472-481` | Rules only fire on map. Resize/move are no-ops on Wayland | Same |
| H3 | Re-set Qt flags + `WA_TranslucentBackground` + fixed size after every resize | `main.py:384-397, 454-464` | `setWindowFlags` drops translucency. Stops blinking and focus steal | Native overlay |
| H4 | Transparent popup: translucent attr + page bg alpha 0 before `load_url` + CSS `!important` | `main.py:429-439`, `Popup.tsx:77-88` | Black/white box behind the pill on Windows | Same |
| H5 | evdev reads `/dev/input/*` directly | `hotkey.py:113-175, 419-513` | No global hotkey API on Wayland. Requires the `input` group | GlobalShortcuts portal first (#19) |
| H6 | Wayland paste: type text via `wtype` / `dotool` / `ydotool`, else Ctrl+V, else pyautogui via XWayland | `clipboard.py:10-13, 26-34, 70-110` | Ctrl+V doesn't paste in terminals. No synthetic input on Wayland | Suspected stray Enter (#37). Escape `\n`. Prefer the portal |
| H7 | `wl-copy` for clipboard, pyperclip fallback | `clipboard.py:61-68` | pyperclip doesn't work on Wayland | |
| H8 | Lazy `pyautogui` import catching `SystemExit` | `clipboard.py:36-51` | `mouseinfo` calls `sys.exit()` when tkinter is missing in bundles | Disappears without Python |
| H9 | Chromium flags: disable timer throttling, backgrounding, occlusion, `IntensiveWakeUpThrottling`, background networking. Re-assigned *after* the pyloid import | `main.py:75-121` | Pyloid clobbers the env var. Meeting timer freezes after 5 min. `fetch()` dies in a backgrounded renderer | Don't drive live state over HTTP from a webview |
| H10 | `QTWEBENGINE_ENABLE_LINUX_ACCESSIBILITY=0` | `main.py:40-41` | Accessibility scanning was a big perf cost on Linux | |
| H11 | Deliberately *no* `--use-gl=egl` / GPU flags | `main.py:82-89` | Crashes startup on Wayland+NVIDIA ("Only --use-gl=angle") | |
| H12 | `reduced-effects` class on Linux (not on the popup) | `App.tsx:11-19`, `index.css:435-439` | Software-rendered WebEngine choked on backdrop-filter. Now a no-op | Popup still uses `backdrop-filter: blur(14px)` (`Popup.tsx:175`) |
| H13 | Monkey-patch `app.get_window_by_id` to a plain dict lookup | `main.py:222-239` | Pyloid RPC did a nested Qt event-loop roundtrip per request and wedged the asyncio thread (Stop button dead) | Avoid a local HTTP RPC layer |
| H14 | `setQuitOnLastWindowClosed(False)` + override `closeEvent` to hide | `main.py:216-220, 769-782` | Ctrl+W / X killed the tray daemon (Pyloid calls `app.quit()` when windows_dict empties) | |
| H15 | Window min size = 80% of the screen | `main.py:784-803` | Intended "never small". **Causes #31/#39** | Remove |
| H16 | Tray "Stop active recording" | `main.py:278-291` | Renderer fetch froze on Wayland+NVIDIA, so the UI Stop button was dead | |
| H17 | Meeting state pushed over Qt WebChannel at 4 Hz instead of HTTP poll | `recording/controller.py:255-370`, `main.py:529-565` | Polling cost 34% CPU and froze in the background | Keep push |
| H18 | `voiceflow://` scheme registered before QApplication + Range handler | `main.py:43-68, 241-249`, `audio_scheme_handler.py` | `<audio>` can't load `file://` from an http origin, and seeking needs Range | |
| H19 | `system_env()` strips PyInstaller `LD_LIBRARY_PATH` etc. for subprocesses | `services/process_env.py`, used `server.py:313-358`, `hyprland.py:61,90`, `app_controller.py:404-412` | Bundled libharfbuzz/libstdc++ crashed xdg-open → chromium and `hyprctl` (GLIBCXX) | Avoid bundling system libs |
| H20 | Skip QDesktopServices on frozen Linux | `server.py:330-338` | Same env leak | |
| H21 | Preload nvidia pip `.so` with RTLD_GLOBAL (twice) | `main.py:7-29`, `services/gpu.py:36-91` | CT2 can't find libcublas inside the venv/AppImage | |
| H22 | Windows cuDNN 9 + cuBLAS downloader into `~/.VoiceFlow/cuda`, added to the DLL path | `services/cudnn_downloader.py:40-160`, `gpu.py:94-127` | CT2 needs cuDNN, and NVIDIA doesn't ship it with the driver (#9) | |
| H23 | CUDA load or runtime failure falls back to CPU int8 | `transcription.py:80-97, 150-168` | Missing cuDNN at runtime | Keep the behaviour |
| H24 | Release CI deletes bundled `libportaudio*` and `libasound*`, but keeps PyAV's `av.libs/libasound-*`, with an assertion | `.github/workflows/release.yml:93-130`, `build.py:45-47` | Ubuntu PortAudio is ALSA-only, and bundled libasound can't find PipeWire/Pulse plugins on Arch | |
| H25 | `execstack -c` on all bundled `.so` | `release.yml:132-140` | Linux 6.8+ rejects RWE GNU_STACK in python-build-standalone libs | |
| H26 | Build on an Ubuntu runner, not Arch | `release.yml` (PR #16/#17) | AppImage required GLIBC 2.43 (#15) | |
| H27 | AppRun sets `QT_QPA_PLATFORM=wayland;xcb` on Wayland | `installer/AppRun:5-11` | Native Wayland needed for Hyprland rules, xcb fallback | |
| H28 | WASAPI loopback opened at `max_output_channels`, then input, then 1 | `recording/audio_source.py:120-170` | PortAudio -9998 "Invalid number of channels" on loopback (`96b0b73`, `13d45be`) | |
| H29 | Linux loopback via a `parec` subprocess with ids ≥1,000,000. No `preexec_fn` | `loopback_pulse.py:17-101`, `loopback.py:61-76`, `audio_source.py:234-300` | PortAudio can't see monitor sources reliably. `preexec_fn` deadlocked in a multithreaded process | Native PipeWire capture |
| H30 | Stereo starvation pad 150 ms | `recorder.py:31-36, 344-360` | parec stalls on PipeWire source suspend froze the recorder | |
| H31 | PTT capture tries 16 kHz, else the device rate plus linear-interp resample | `audio.py:219-243, 273-282` | Many devices reject 16 kHz | Use a proper resampler |
| H32 | SQLite `timeout=5` + `busy_timeout=5000` | `database.py:23-34` | Sync sqlite inside async RPC could wedge the server | |
| H33 | Windows named mutex + FindWindow focus | `main.py:152-205` | Pyloid `single_instance` failed and left multiple tray icons (#4) | |
| H34 | Tear down CT2 in `aboutToQuit` | `main.py:823-828`, `app_controller.py:149-168` | SIGABRT race with libcuda atexit. Leaked parec corrupted PipeWire routing | |
| H35 | `UiEventBridge` QueuedConnection | `services/ui_event_bridge.py` | Qt UI from hotkey/audio threads | |

---

## 6. User complaints (GitHub: 23 issues, 31 PRs, read-only)

| Theme | Issues / PRs | Summary | v2 requirement |
|---|---|---|---|
| Hotkeys don't fire | #1 (Win, Ctrl+Win), #19 (KDE Wayland, evdev perms), #38 (Win11 Win-key), #7 (remap stuck/wrong), PR #36 (hold stuck after missed key-up) | Most common failure across OSes | R9-R15 |
| Paste wrong or missing | #37 (stray Enter, Arch/Hyprland, Discord/OpenCode), PR #36 (Ctrl+V not reaching Notepad) | Silent data loss / sends messages | R16-R20 |
| Webview rendering | #10 (white screen Win10), #7 (UI flicker every 3-4 s) | Qt WebEngine fragility | R24, R61 |
| Linux packaging | #15 (GLIBC 2.43 AppImage on Kubuntu/Debian), 868 MB artifacts | Built on Arch, Python bundle | R61-R62 |
| Window sizing | #31, #39 (can't resize, ultrawide, Win11 and Ubuntu) | `main.py:796` min size | R65 |
| Model download/cache | #18 (stuck download on upgrade), #26 (no delete, fixed v1.6.1), PR #47 (open: cancel corrupts cache, WinError 32) | | R28-R31 |
| GPU setup | #9 (cuDNN 9 vs CUDA 13, RTX 5080) | Manual cuDNN pain | R32 |
| Hang after repeated use | #7 (processing dots forever) | Possible model/thread leak | R4-R5 |
| Meeting recording | #43 (Cannot start a recording, open) | Opaque error | R43 |
| Links don't open | #1, #19 ("Report issue"/"Star" do nothing) | Env leak (H19) | R67 |
| Feature asks | #3 toggle (done), #8 prepend space (done), #2 audio attachments (done), #19 show model path + record button, #27/#28 SenseVoice, #44 NPU, #45 VibeVoice, #46 Chinese UI | | R29, R33, R70 |
| Project health | #11 "abandoned?", #40 / PR #41 missing CONTEXT.md, PR #42 pin pnpm | | |

---

## 7. Visual identity to keep

| Element | Value | Source |
|---|---|---|
| Palette, dark (default) | bg `#09090b`, surface `#111113`, elevated `#1a1a1d`, text `#fafafa`, muted `#a1a1aa`, border `rgba(255,255,255,.06)`, destructive `#f87171` | `src/index.css:119-160` |
| Palette, light | bg `#fafafa`, surface `#fff`, text `#09090b`, muted `#71717a`, secondary `#f4f4f5`, border `rgba(9,9,11,.10)`, destructive `#ef4444` | `index.css:72-117` |
| Accent (both themes) | green ramp `#4ade80` / `#22c55e` (primary, ring) / `#16a34a`. Selection = accent at 30% | `index.css:81-83, 189-192` |
| Recording red | `#ef4444`, faint `rgba(239,68,68,.18)` | `Popup.tsx:23-24` |
| Fonts | Display/headings: Clash Display 500. Body: Inter. Mono: JetBrains Mono. **Loaded from CDN (Fontshare + Google)**; v2 must bundle them (check licences: Clash Display is under the Fontshare licence, Inter is OFL) | `index.css:17-21`, `index.html:16-19` |
| Type scale | Page H1 `text-4xl md:text-5xl tracking-tight leading-[1.05]`. Meeting timer `text-7xl md:text-[7rem] tabular-nums` | `HomePage.tsx:216`, `MeetingRecorderPage.tsx:423` |
| Radius | 6 / 8 / 12 px (+16 legacy). Pills fully rounded | `index.css:23-27` |
| Surfaces | Flat `.panel` (surface + 1px border + 12px radius). 24px dot-grid `.bg-dots` at 4-6% opacity. No glass, no gradients, no orbs (legacy shims flattened) | `index.css:234-318` |
| Badge | mono 12px, accent text, accent 10% fill, 30% border | `index.css:322-335` |
| Scrollbar | 6px, foreground at 8% | `index.css:195-204` |
| Popup pill | `rgba(9,9,11,.78)` + `1px rgba(255,255,255,.08)` + blur 14px + shadow `0 4px 20px rgba(0,0,0,.25)`, padding `5px 10px`, gap 8px. Idle is a 32x4 bar at 18% white. Window 110x18 idle / 190x50 active, 100 px above the bottom | `Popup.tsx:25-26, 143-178`, `main.py:314-317` |
| Popup content | 6px status dot. Mono 10px model label (`lg·v3`, `sm·en`). 1x10 hairline divider. 5 amplitude bars 2px wide, height `3 + amp*11*(1-0.18*|i-2|)`, 60 ms height transition. Meeting: uppercase mono 10px `MEETING`/`PAUSED`, letter-spacing .25em, Clash 12px tabular duration | `Popup.tsx:180-330` |
| Motion | Enter `opacity 0, y 4, scale .94` to rest, exit `y -2, scale .96`, 220 ms `cubic-bezier(.4,0,.2,1)`. Idle bar `scaleX .6` at 180 ms. Pulse 1.2 s (accent dot). REC ring 1.6 s `cubic-bezier(.215,.61,.355,1)` expanding 0 to 8-10px. Spinner 0.8 s linear. Wave dots 1 s, 0.15 s stagger. Shimmer 2 s. All gated by `prefers-reduced-motion` | `Popup.tsx:142-165, 415-444`, `index.css:211-230, 345-395, 441-448` |
| Logos / icons | `public/dark-logo.png`, `public/light-logo.png`, `src-pyloid/icons/icon.png/.ico/.icns`, `media/logo-*.png`, favicons + webmanifest in `public/` | |
| Screenshots for reference | `media/dashboard.png`, `onboarding.png`, `model-picker.png`, `meetings-*.png` | |
| Icon set | lucide-react | `package.json` |

framer-motion is only used by `Popup.tsx`. Everything else is CSS keyframes plus `tailwindcss-animate`. A native overlay can reproduce the motion without the library.

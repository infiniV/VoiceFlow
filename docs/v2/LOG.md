# VoiceFlow v2 decision log

One row per unit as it lands. Verdicts: VERIFIED, NOT VERIFIED, INCONCLUSIVE.

| Unit | SHA | Verdict | Evidence |
|---|---|---|---|
| U0.1 subtract v1 | 8ac0738 | VERIFIED | `git ls-files \| grep -E "src-pyloid\|pyproject\|VoiceFlow.spec"` prints nothing. Tracked files are the keep list plus `docs/v2/`. |
| U0.2 workspace + vf-core | 0595596 | VERIFIED | `cargo check --workspace` passes. `cargo test -p vf-core`: 29 passed (one test per reducer row, stale-session events, R50 round-trip with every field changed, duplicate chords, chord parse/display). |
| U0.3 app skeleton | 53c08cd | VERIFIED | Live on Hyprland 0.56.2 + NVIDIA, `docs/v2/evidence/u03-dashboard-live.sh 3`: tray registered as SNI; tray "Open" clicked over dbusmenu three times, dashboard RENDERED 3/3; WebKitWebProcess exited 126 / 121 / 119 ms after close (gate 5 s). WebKitWebProcess RSS with dashboard open 280–283 MB. Perf: idle main-process RSS with no window 183,140 KB (debug build; WebKitNetworkProcess stays alive at ~100 MB). |
| U0.4 gates | 2853cf6 | VERIFIED (local) | `scripts/check.sh` exit 0. Renaming `LevelEvent.rms` made it exit 1 at the bindings drift step; reverted. CI run on three OSes: https://github.com/infiniV/VoiceFlow/actions/runs/51568973064 |

## Decisions and deviations from PLAN/CONTRACTS

1. **`Phase::Cleaning { s, text }`.** The reducer holds the after-rules text so `CleanupFailed` delivers it without help from the runtime. CONTRACTS §4 updated.
2. **Reducer cells the table left open**, now in CONTRACTS §4: a start input during `Failed` starts recording; `CliStop`/`CliToggle` end a Hold recording too; `Cancel` during `Transcribing`/`Cleaning` aborts. `Delivering` ignores `Cancel`.
3. **gtk 0.19 and webkit2gtk-sys 3.1**, because Tauri 2.13.1 links them (research 03 pinned 0.18 / 2.0). The `gtk-layer-shell` crate (0.8.2, latest) still requires gtk 0.18, so the `layer-shell` feature of vf-platform uses a direct FFI binding to libgtk-layer-shell instead.
4. **The WebKit env policy lives in `vf_platform::linux_env` from W0**, so U1.platform has nothing to move.
5. **Tauri plugins:** single-instance, autostart, dialog and log in W0. The updater waits for U2.runtime, which owns its config. Store, clipboard-manager and positioner are left out: settings live in SQLite, vf-output owns the clipboard, and nothing is tray-anchored.
6. **TypeScript 6.0.3, not 7.1.2:** typescript-eslint 8.77 supports TypeScript < 6.1.
7. **Imported models** use ids with the `custom:` prefix; `Settings::validate` accepts them.
8. **Shapes CONTRACTS §5 named but did not define** (`Paths`, `ModelRow`, `HistoryQuery`, `Page<T>`, `Stats`, `LearningMetrics`, `RecordingDetail`, `ExportFormat`, `ProviderRow`) live in `vf-core/src/api.rs`.
9. **Hyprland 0.56 takes Lua dispatchers.** `hyprctl dispatch focuswindow ...` fails; use `hyprctl dispatch 'hl.dsp.focus({ window = "address:0x…" })'` and `hyprctl dispatch 'hl.dsp.window.close({ window = "address:0x…" })'`.
10. **Toolchain here:** pnpm 12.29 comes from mise's Node 24.14.0 (`PATH=/home/infiniv/.local/share/mise/installs/node/24.14.0/bin:$PATH`). Rust 1.99.1 from Arch, no rustup.
11. **Prerequisites** (`gtk-layer-shell`, `vulkan-headers`) were missing at 15:20 and again before W1 (15:49). STT builds CPU-only and vf-platform builds without `layer-shell` until they appear.

# Agents working on VoiceFlow v2

- **Gates:** `scripts/check.sh` runs everything CI runs (fmt, clippy, tests, bindings drift, frontend) plus, on Linux, clippy and tests of the `e2e` feature. Run it before you hand work back.
- **Live proof, headless:** `scripts/agent-e2e.sh` builds the `e2e` binary, runs dictation → learning → dictation → meeting → transcribe on a throwaway data dir, prints PASS/FAIL lines and exits 0 only on pass. Nothing appears on screen or plays through the speakers.
- **Driving one feature:** read `.claude/skills/verify-voiceflow/SKILL.md` (Launch, Doctor, Drive, Evidence, Cleanup, Known failure modes) and the recipe in `.claude/skills/verify-voiceflow/features/`. The harness is `scripts/vf-agent`.
- **Hard rules:** no visible window, tray icon, focus or cursor change, keystrokes into real windows, `pw-play` or reads of the operator's clipboard. Never run `scripts/e2e-linux.sh` without the operator's explicit go. Kill only PIDs you started, never by name. Never touch `~/.VoiceFlow`, the real keyring or the default data dir.
- **Every bug or mistake you hit adds a check** to `scripts/agent-e2e.sh`, `scripts/vf-agent doctor`, or the skill's Known failure modes, in the same change.
- Decisions and evidence: `docs/v2/LOG.md`; shapes: `docs/v2/CONTRACTS.md`; bindings `app/src/lib/bindings.ts` are generated (`cargo test -p voiceflow export_bindings`), never hand-edited.

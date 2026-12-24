Read /home/infiniv/.claude-four/skills/poteto-mode/worker.md before anything else.

Goal: build VoiceFlow v2.0.0, a from-scratch rewrite of the VoiceFlow dictation app on Tauri 2.13 + React 19 + a Rust core with transcribe.cpp. It should be light (15–40 MB installers), fast (decoding happens while the key is held), work across Linux desktops, learn from corrections, and keep Meeting Mode. Today's target is the full app verified live on this Linux (Hyprland) machine. macOS and Windows code must compile in CI.

The plan is approved. Execute it exactly:
- Plan: /data/voiceflow-v2/planning/PLAN.md. This moves to `docs/v2/PLAN.md` inside the repo in U0.1.
- Contracts: /data/voiceflow-v2/planning/CONTRACTS.md
- Evidence: /data/voiceflow-v2/planning/research/01–07
- STT spike (working transcribe-cpp build and the measured baseline): /data/voiceflow-v2/spikes/stt-spike. Models: /data/voiceflow-v2/spikes/models/ (jfk.wav and cohere-nano-Q4_K_M.gguf).
- v1 source, read-only: /home/infiniv/Work/Project/VoiceFlow. Its `main` has the operator's uncommitted changes; never touch them.

State at handoff (15:20):
- The planner already created the worktree at /data/voiceflow-v2/repo on new branch `v2` from `main` (f63609a). U0.1 starts from there and does the deletion, then moves /data/voiceflow-v2/planning into `docs/v2/`.
- The prerequisites are NOT installed yet. `pkg-config gtk-layer-shell-0` is missing and `/usr/include/vulkan/vulkan.h` is missing. Until the operator installs them:
  - build `transcribe-cpp` CPU-only;
  - put the gtk-layer-shell code in vf-platform behind a cargo feature `layer-shell`, enabled for release builds, with local checks run without it.

  Re-check with `pkg-config --modversion gtk-layer-shell-0 && ls /usr/include/vulkan/vulkan.h` before W1 and before W3. Turn each on as soon as it appears. Mark the overlay and Vulkan gates NOT VERIFIED if they never do.
- The time budget in PLAN.md assumed a 14:55 start, and this one starts at 15:20. Expect the dictation loop to be verified at about 17:45 and the full set at about 18:10. Hold the cut line: dictation before Meeting Mode.

How to run it:
1. Run W0 yourself, or with one worker, serially (U0.1 to U0.4). Check every box with evidence before W1.
2. W1: run /pstack:swarm with ten workers, one per U1 section, all in one message. Each brief stands alone and contains:
   - its PLAN section verbatim;
   - the CONTRACTS path;
   - the W0 tip SHA;
   - its worktree path `/data/voiceflow-v2/wt/<name>` on branch `v2-<name>`;
   - `CARGO_TARGET_DIR=/data/voiceflow-v2/target/<name>` and `CARGO_BUILD_JOBS=3`;
   - the one directory it may write.

   Workers report `PASS | ISSUES | BLOCKED` with branch, SHA and evidence. Merge every PASS into `v2`, then run `scripts/check.sh` on the merge.
3. W2: one worker, U2.runtime. Gate it on `scripts/e2e-linux.sh` passing on this session.
4. W3: /pstack:swarm with the four U3 workers in parallel. U3.comments is /no-comments over `main...v2`.
5. Push `v2` and open the PR `v2` → `main`, ready for review. Do not merge.

Keep a decision log at `docs/v2/LOG.md`, one row per unit as it lands (SHA, verdict, evidence). A verdict is VERIFIED, NOT VERIFIED or INCONCLUSIVE; never round INCONCLUSIVE up. Note: the operator's 5 pm cut falls inside W2. If W1 runs late, wire the dictation path before Meeting Mode.

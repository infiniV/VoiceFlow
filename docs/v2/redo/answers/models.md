# Speech models and transcript quality

**FINAL, 2026-12-25.** The owner stopped the wait, so the comparison with other models was cut short; §5 says what is missing. Measured on the laptop (RTX 3060, 6 GB, shared with a game and renders). The coordinator rescored every WER, cut, whisper and learning figure below from the raw files.
Raw results: not in the repo, `~/voiceflow-redo/answers/models/` on the build server. Scripts: `../evidence/models/`. Tool: branch `laptop/q-models` (`bench/stt`, `crates/vf-bench`). Labels: **M** measured, **S** read in code or docs, **G** guess.
WER is the share of words wrong, on public licensed clips. It uses whisper-normalizer 1.1.1; 0.1.12 splits contractions and scores worse.

## 1. Verdict
1. **Keep Cohere Transcribe 2.0 Nano Q8 (528 MB), language Auto, style verbatim, as the default.** Nothing measured says to change it, and no rival has a valid result yet.
2. **The model does not lose speech. Our worker does.** The speech gate throws away whole recordings before the model sees them.
3. **Our cuts at short pauses cause the odd sentence breaks** and add errors.
4. **Learning from corrections makes transcripts worse** as shipped.

## 2. Numbers
### Nano Q8 on whole clips (M, 716 clips, 4.6 h)
No cuts at pauses, but the speech gate still on. 5 clips came back empty, all whispered and 22 to 56 s long, each dropped by the gate with 0 decodes. No clip the model decoded was empty.

| Set | Clips | WER |
|---|---|---|
| Dictation | 73 | 4.1% |
| Dictation with fan noise | 17 | 1.8% |
| Dictation, noise at 5 dB | 40 | 10.2% |
| Indian English | 150 | 3.8% |
| Eight other accents | 200 | 9.4% |
| Technical terms | 70 | 10.8% |
| Disfluent speech | 150 | 2.8% |
| Whispered dictation | 16 | 30.4%, mostly the 5 dropped clips |

Cloud services on the same 73 dictations, from their published October 2026 output: Gemini 2.9%, ElevenLabs 3.6%, AssemblyAI 3.7%, Deepgram 7.5%. These came from the draft and were not rescored.

### Empty output (M)
| Test | No gate | Today's worker |
|---|---|---|
| 1,148 random 2 to 35 s windows of speech | 0 empty (95% upper bound 0.3%) | not run |
| 640 clips with 16 faults (very quiet, clipped, noise, hum, reverb, silence) | 0 empty, Q8 and Q4 | run spoiled by GPU memory, discarded |
| 160 whispered windows, 3 to 15 s | 0 empty, GPU and CPU | **31 empty (19%)**, all with 0 decodes |
| Words kept on those 160 | 2,942 | **1,877 (64%)**; 3 clips also hit GPU memory errors |

Cause (S): `worker.rs`, `finish()`. Under 250 ms above speech probability 0.5, the audio is never decoded. This matches the owner's "0 ms decode, 0 characters" log line; that it caused those exact takes is **G**. Handy #2648 is not reproduced by the model alone.

### Cutting at pauses (M, same clips and model)
| Set | Clips | WER whole / cut | False sentence ends per 1,000 words, whole / cut |
|---|---|---|---|
| Dictation | 37 | 3.8 / 5.3 | 9 / 38 |
| Technical | 24 | 9.6 / 13.4 | 10 / 32 |
| Fan noise | 17 | 1.8 / 3.9 | 9 / 47 |
| Noise at 5 dB | 20 | 8.7 / 15.5 | 13 / 32 |

Those four together: +3.5 points [2.4, 4.8]. Accents: +1.3 [0.8, 2.1]. No clear change on Indian English (75) or disfluent speech (75).

### Style `clean` with language `en`, against `verbatim` with Auto (M; both settings changed at once)
Prepared dictation: -0.3 points [-0.5, -0.2]. Accents: **+3.2 [2.4, 4.1]**. Disfluent speech against its fluent version: 15% wrong instead of 18%. Offer it at most as an option, after testing style and language separately.

### Learning (M, simulated with the shipped code: every transcript corrected to the reference)
293 clips: 3 better, **52 worse**. It learned "all -> old" and "already -> already and". With a gate (the new form holds a word outside a 60,000-word everyday list, and the old form is not one everyday word): 0 worse, 0 better. The benefit is unproven, because few terms repeat in these clips.

### Other
- Spoken punctuation: "period" as an ordinary word became a full stop 4 times out of 4 in 37,572 words (M, draft figure).
- GPU memory: with a game on the same card, 94 of 640 Nano decodes failed (M, draft figure; that run was discarded). The supervisor replays on the CPU, then stays on the CPU until the model is reloaded (S).

## 3. What to build
1. **Never drop a recording because of the gate.** Use it to find pauses only. If it heard nothing, decode the whole clip without it. First run the `hush` set (950 clips of silence and noise) to see what the model writes when nobody speaks; that was not measured.
2. **Stop cutting at 300 ms pauses after 1 s.** Aim for the accuracy of whole clips. Start with segments of at least 4 s (the model card's advice, S) and longer pauses, and try one final decode of the whole clip when it is under 28 s. The right values are not measured, and longer segments cost time after release. Accept a setting only if false sentence ends stay near 10 per 1,000 words and release-to-text meets the target in `dictation-loop.md`.
3. **At 28 s without a pause, cut at the quietest point.** Today it cuts mid-word (S).
4. **Keep the text of a decode that was cut off.** `tc.rs` keeps partial text only for `OutputRepetition`; Cohere ends a loop in `OUTPUT_TRUNCATED`, which fails the whole take (S).
5. **Learning asks first, and never learns an everyday word.** Use the gate above.
6. **Spoken punctuation off by default.** The model punctuates by itself.
7. **After a GPU memory error, use the CPU for that take and try the GPU again on the next.**
8. **Remove `stt.incremental`,** which nothing reads. Fix `catalog.json`: the runtime has word timestamps for Cohere and a vocabulary for Whisper (S).

## 4. Run it again
`bench/stt/fixtures.py <dir>` rebuilds the clips from pinned public datasets. `../evidence/models/models.txt` has model links. `bench/stt/bench.py run <dir> <model> [policy=full|worker] [style=] [lang=]` runs one setting. Accuracy can be measured on a CPU. The scripts in `../evidence/models/` have laptop paths at the top; change them first.

## 5. Not verified
- **Other models.** Parakeet Ultra failed on 18 of 364 clips and Parakeet Unified on 45 of 364, from GPU memory; both are in `failed-gpu-memory/` and must not be used to rank them. Parakeet TDT v3, full Cohere 2, Whisper turbo and Qwen3-ASR have no scored run. Ultra appears to need more memory than Nano on long clips.
- **Speed.** Every time in the raw files was taken on a busy machine. Use none of them.
- Silence and noise without speech; any cut setting besides today's; Nano Q4 accuracy (only its empty rate); other languages; meetings and speaker separation; custom vocabulary; AI cleanup models.
- The owner's own voice and microphones.

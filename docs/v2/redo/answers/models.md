# Models and transcript quality (WORKING DRAFT, measurements running)

Findings saved as they land. Raw evidence: `/data/voiceflow-v2/redo/answers/models/`, bench data `/data/voiceflow-v2/redo/bench`, tool on branch `q-models` (`bench/stt`, `crates/vf-bench`).

## Established so far (source reading)
- transcribe.cpp 0.6.0 gives Cohere 2 / Nano a `clean` transcript style (one prompt token; drops fillers, repeats, false starts). `tc.rs:91` never sets it, so the app runs `verbatim` and then strips fillers with rules. (sourced: docs/models/cohere-v2.md, model card)
- The model card says to merge VAD segments shorter than 4 s and to pass the language on short clips. `worker.rs:50-54` cuts at 300 ms of silence once a segment is 1 s long, and the default language is Auto. (sourced)
- cohere_v2 has no repetition stop: a loop ends in OUTPUT_TRUNCATED. `tc.rs:101` keeps partial text only for OutputRepetition, so a truncated decode fails the whole dictation. (sourced)
- `worker.rs:154-161` cuts mid-word after 28 s without a pause. (sourced)
- `stt.incremental` ("Decode while you speak") is shown in settings and read by nothing. (sourced)
- catalog.json says Cohere has no word timestamps and Whisper no vocabulary; the runtime has both. (sourced)
- Published cloud transcripts rescored on the same 73 dictations: Gemini 2.9% WER, sentence-end F1 95; ElevenLabs clean 3.6%, 93; AssemblyAI 3.7%, 88; Deepgram 7.5%, 78. (measured, their Oct 2026 outputs)
- Empty output, Nano Q8, Vulkan, auto language, verbatim, no VAD gate: 0 of 1,148 random 2-35 s windows of real speech (upper 95% bound 0.3%). One near-empty. So the Handy #2648 failure is not a general rate; stress conditions (level, noise, silence) are being tested next. (measured)
- Handy #2648 is open, reporter has VAD off, language "en", Q8; maintainer has not reproduced it. (sourced)
- **The VAD gate loses whole dictations.** On 16 real whispered dictations (CC-BY set), Silero's gate (`worker.rs:167`, speech probability >= 0.5 for at least 250 ms) dropped 5 whole recordings of 22-56 s with 0 decodes. That is the operator's "0 ms decode, 0 characters" signature. The model itself returned nothing on 0 of 716 full clips. (measured, Nano Q8, Vulkan)
- 640 stressed clips (16 faults: -65 dB gain, clipping, phone band, 0 and -5 dB noise, hum, leading/trailing silence, reverb): Nano Q8 returned nothing on 0. (measured)
- Nano Q8 full-clip baseline, 716 clips/4.6 h: WER dictation 4.5% [3.7-5.3], Indian English 3.8% [3.2-4.5], 8 accents 9.4% [8.1-10.9], technical 10.9% [9.5-12.5], noise at 5 dB 10.7%. (measured)

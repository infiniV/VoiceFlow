# 02 — Speech-to-text state of the art for VoiceFlow v2 (as of 2026-12-24)

Scope: local + cloud STT for push-to-talk (PTT) dictation and Meeting Mode. Research only; no models were run.

**Evidence labels.** `[M]` = I pulled it myself today from a registry/API/database (not inference I ran).
`[R-OAL]` = HF Open ASR Leaderboard, live app config v1.21.0 dated 2026-12-23 (fetched 2026-12-24).
`[R-tc]` = transcribe.cpp `catalog.db` (generated 2026-12-07, measured by the transcribe.cpp authors on
Ryzen 7 4750U CPU/Vulkan, Apple M1/M4/M4 Max CPU/Metal; GGUF Q8_0 unless noted). `[R-vendor]` = model
owner's own claim. `[R-2nd]` = second-hand (blog/aggregator), flagged. `[G]` = my estimate.

---

## 0. TL;DR recommendations

| Decision | Pick | Why (key numbers) |
|---|---|---|
| **Default dictation model** | **Cohere Transcribe 2 Nano** (456M, Apache-2.0, 14 langs, released 2026-12-04), GGUF **Q8_0 503 MB** (Q4_K_M 319 MB) | Best open model <1B on OAL: 5.77 avg WER vs Parakeet v3 7.04, Whisper turbo 8.75 `[R-OAL]`. Faster than Parakeet on CPU: 11 s clip in 528 ms on Ryzen 4750U CPU, 339 ms Vulkan `[R-tc]`. Word timestamps, auto language ID, verbatim/clean modes. HushBench (non-speech → output) 0.61% vs 48.71% for its predecessor `[R-vendor]`. Gap: no decode-time vocabulary biasing. |
| **Default runtime** | **transcribe.cpp** (ggml/GGUF, MIT) v0.6.0 2026-12-07 | One C library, 60+ model variants (Cohere 2, Parakeet, Canary, Qwen3-ASR, Whisper, Moonshine, Granite, Voxtral), plus Silero VAD, Sortformer/Nemotron diarization, language ID. CPU + Metal + Vulkan + CUDA + ROCm. Bindings: Rust crate, npm, PyPI, Swift. This is what Handy ships (moved all models to it, Handy v0.10.x). |
| **Dictionary-boost alt / EU-25** | **Parakeet TDT 0.6B v3 family**: stock v3 (CC-BY-4.0) or fine-tune **qvac/TranscribePsy2-0.6B** (Apache-2.0, 2026-12-01, OAL 5.88) — Q8_0 ~705 MB / Q4_K_M ~463 MB | Same speed class (11 s in 729 ms CPU / 453 ms Vulkan 4750U `[R-tc]`), 25 European languages, and the only family with decode-time phrase boosting in every runtime (transcribe.cpp, sherpa-onnx, parakeet-rs, FluidAudio). |
| **Low-end CPU** | **parakeet-tdt_ctc-110m** (EN, CC-BY-4.0) Q8_0 129 MB; multilingual low-end = Cohere 2 Nano Q4_K_M 319 MB | 110m: 35 s audio in 790 ms on 4750U CPU (44.7× RT), FLEURS-en 6.11% `[R-tc]`. Moonshine streaming tiny (48 MB) is faster but FLEURS-en 18.2% `[R-tc]`. |
| **Max accuracy (local)** | **Cohere Transcribe 2** (2.1B, Apache-2.0) Q8_0 2.24 GB / Q4_K_M 1.34 GB; GPU recommended | #1 open model on OAL, 4.97 avg; FLEURS-14 avg 2.99% `[R-vendor]`. 35 s audio: 7.7 s CPU / 3.9 s Vulkan on 4750U `[R-tc]` → GPU-only for PTT. |
| **Multilingual** | Cohere 2 / 2 Nano for its 14 langs; Parakeet-v3 family for other EU langs; **Whisper large-v3-turbo** (Q4_K_M 511 MB, 99 langs) for the long tail | Whisper turbo is the only broad-coverage option but slow on CPU: 35 s in 20.4 s on 4750U CPU, 9.6 s Vulkan, 0.69 s M4 Max Metal `[R-tc]`. |
| **Streaming** | Do **not** make a streaming model primary. Use VAD-segmented incremental offline decoding while the key is held; optional live preview from **parakeet-unified-en-0.6b** (same model runs streaming + offline) | Streaming models lose accuracy: Nemotron 3.5 streaming 11.09, Voxtral Realtime 9.72 vs Nano 5.77 `[R-OAL]`. |
| **VAD** | **Silero VAD v6.3** (MIT, 2026-11-23, ~1.2 MB) | Better short-pause detection, ~0 ms median end-of-speech delay `[R-vendor]`; built into transcribe.cpp, sherpa-onnx, whisper.cpp. Pure-Rust alt: **earshot 2.0.0** (2026-11-28). Avoid TEN VAD (Agora non-compete licence). |
| **Meeting pipeline** | Per-channel: Silero VAD → ASR (Cohere 2 Nano/2, word timestamps) on L (mic = "Me") and R (loopback) → diarize **R only** with **Nemotron-3-Diarization** (≤8 speakers, Q8_0 104 MB) → merge by timestamps; cross-channel energy gate for bleed | Nemotron-3-Diarization DER 9.21% AMI-IHM vs Sortformer v2.1 14.23% `[R-tc]`; open licence (OpenMDW-1.1). |
| **Cloud option** | Groq `whisper-large-v3-turbo` ($0.04/h) for cheapest; ElevenLabs Scribe v3 ($0.20/h), AssemblyAI STT-3.7 ($0.21/h), Mistral Voxtral Mini Transcribe 3 ($0.21/h) for accuracy + keyterms | See §6. |

**Smallest cross-platform install:** transcribe.cpp native lib + one model. Native package sizes (npm unpacked,
`[M]`): macOS arm64 Metal 9.4 MB; Linux x64 CPU+Vulkan 64.1 MB; Windows x64 CPU+Vulkan 54.1 MB. Model on
first run: Cohere 2 Nano Q8_0 503 MB (or Q4_K_M 319 MB). Total ≈ 330–570 MB, with no Python runtime (v1 shipped
Python + faster-whisper/CTranslate2). CUDA builds are optional extra downloads; Vulkan covers NVIDIA/AMD/Intel GPUs.

---

## 1. Local models

### 1a. Main table

WER columns: **OAL** = Open ASR Leaderboard v1.21.0 (2026-12-23) 9-set English short-form average (7 public + 2
private sets; *not comparable to 2025 OAL numbers*, whose 8-set average was different) `[R-OAL]`.
**FLEURS-en** = transcribe.cpp's own run, best quant `[R-tc]`. Latency = ms to transcribe the 11 s JFK clip, Q8_0 `[R-tc]`.
Dates = HF repo creation (`createdAt`, `[M]` from HF API) unless a card states a release date.

| Model | Params | Release | Langs | OAL avg | FLEURS-en | CPU 4750U ms (×RT) | GPU ms: 4750U Vulkan / M4 Metal | Streaming | License | Runtimes |
|---|---|---|---|---|---|---|---|---|---|---|
| Cohere Transcribe 2 | 2.1B | 2026-12-04 | 14 | **4.97** | 3.27 | 1972 (5.6×) | 1137 / n/a | no | Apache-2.0 | transformers ≥5.27, vLLM, transcribe.cpp, sherpa-onnx, parakeet-rs (ORT/burn), FluidAudio (CoreML) |
| Cohere Transcribe 2 Nano | 456M | 2026-12-04 | 14 | **5.77** | 4.05 | 528 (20.8×) | 339 / n/a | no | Apache-2.0 | same as above |
| Cohere Transcribe 03-2026 | 2.0B | 2026-03-24 | 14 | 6.72 (vendor, OAL v1.18) | 5.08 | 2399 (4.6×) | 1434 / 363 | no | Apache-2.0 (gated) | same + Handy |
| Parakeet TDT 0.6B v2 | 617M | 2025-04-15 | en | 6.93 | 4.11 | 696 (15.8×) | 416 / 129 | no | CC-BY-4.0 | NeMo, transcribe.cpp, sherpa-onnx, parakeet-rs, FluidAudio, MLX |
| Parakeet TDT 0.6B v3 | 627M | 2025-08-04 | 25 EU | 7.04 | 4.83 | 729 (15.1×) | 453 / 144 | no | CC-BY-4.0 | same as v2 |
| qvac TranscribePsy2-0.6B (v3 fine-tune) | ~0.6B | 2026-12-01 | 25 EU | 5.88 | n/a | ≈v3 `[G]` | ≈v3 `[G]` | no | Apache-2.0 | NeMo; vendor GGUF builds (runtime fit unverified) |
| OpenWhispr ribbon-1 (v3 fine-tune) | 0.63B | 2026-12-07 | 25 EU | 5.92 | n/a | ≈v3 `[G]` | — | no | **AGPL-3.0** | sherpa-onnx |
| FluidVoice fluid-speech-pro (v3 fine-tune) | 627M | 2026-10-30 | 25 EU | 6.06 | n/a | ≈v3 `[G]` | — | no | CC-BY-4.0 | transformers |
| moondream parakeet-ultra | 627M | 2026-09-22 | 25 EU | 6.56 | 4.26 | 733 | — | no | CC-BY-4.0 | transcribe.cpp |
| parakeet-unified-en-0.6b | 618M | 2026-04-07 | en | not listed | 3.99 | 712 (15.4×) | 448 / 136 | **yes + offline** | NVIDIA Open Model | NeMo, transcribe.cpp, parakeet-rs, FluidAudio |
| nemotron-labs-unified-asr-0.6b | 626M | 2026-08-21 | 25 | not listed | 4.74 | 787 | — | yes + offline | NVIDIA Open Model | transcribe.cpp, parakeet-rs |
| Nemotron 3.5 ASR Streaming 0.6B | 637M | 2026-05-15 (card: HF 06/04/2026) | 40 locales | 11.09 | 7.90 | 951 (11.6×) | 640 / 212 | **yes** (80–1120 ms chunks) | OpenMDW-1.1 | NeMo, transcribe.cpp, sherpa-onnx, parakeet-rs |
| nemotron-speech-streaming-en-0.6b | 618M | 2025-12-17 | en | 7.47 | 6.43 | 743 | — | yes | NVIDIA Open Model | same |
| parakeet-tdt_ctc-110m | 114M | 2024 | en | n/a | 6.11 | 199 (55×) | — | no | CC-BY-4.0 | transcribe.cpp, sherpa-onnx |
| Canary 1B v2 | 980M | 2025-08-04 | 25 EU | 8.43 | 4.47 | 1154 (9.5×) | 759 / 235 | no | CC-BY-4.0 | NeMo, transcribe.cpp, sherpa-onnx, transcribe-rs |
| Canary 180M Flash | 189M | 2025 | 4 | n/a | 5.98 | 438 (25×) | — | no | CC-BY-4.0 | same |
| Canary-Qwen 2.5B | 2.5B | 2025-06-26 | en | n/a | 3.58 | 3871 (2.8×) | 2471 / 745 | no | CC-BY-4.0 | NeMo, transcribe.cpp |
| Qwen3-ASR 1.7B | 2.0B | 2026-01-28 | 30 (+dialects) | 6.15 | **3.23** | 4102 (2.7×) | 2473 / 829 | no | Apache-2.0 | transformers, vLLM, transcribe.cpp, sherpa-onnx |
| Qwen3-ASR 0.6B | 0.8B | 2026-01-28 | 30 | 7.07 | 4.23 | 1860 (5.9×) | 1025 / 374 | no | Apache-2.0 | same |
| IBM Granite Speech 5.0 470M TurboCTC | 473M | 2026-08-04 (multilingual rev 2026-10-21) | 7 | 7.41 | 4.61 | 615 (17.9×) | 589 / 98 | no | Apache-2.0 (a `-nc` variant is CC-BY-NC) | transformers, transcribe.cpp |
| IBM Granite Speech 5.0 2B | 2.3B | 2026-10-07 | 7 | 6.68 | n/a | — | — | no | Apache-2.0 | transformers |
| IBM Granite Speech 4.1 2B | 2.3B | 2026-04-16 | 6 | 7.03 | 4.14 | — | — | no | Apache-2.0 | transformers, transcribe.cpp |
| Mistral Voxtral Mini 4B Realtime 2602 | 4.4B | 2026-01-21 | 13 | 9.72 | 6.27 | 19763 (0.6×) | 14951 / 4713 | **yes** (240 ms–2.4 s delay) | Apache-2.0 | vLLM, transcribe.cpp |
| Voxtral Mini 3B 2507 / Small 24B 2507 | 4.7B / 24B | 2025-07 | 8 | 8.32 / 7.44 | 3.89 / 3.55 | too slow for PTT | — | no | Apache-2.0 | vLLM, transcribe.cpp |
| Kyutai STT 1B en_fr / 2.6B en | 1B / 2.6B | 2025-06 | en,fr / en | n/a | n/a | — | — | yes (0.5 s / 2.5 s delay) | CC-BY-4.0 | Kyutai Rust/candle server, MLX, PyTorch (repo last push 2026-01-26) |
| Moonshine v2 streaming tiny/small/medium | 44M/140M/265M | 2026-02 (paper arXiv 2602.12241) | en | n/a | 18.18 / 8.55 / 7.87 | 146 / 620 / 817 | med 560 / 284 | yes | MIT | moonshine lib, transcribe.cpp, sherpa-onnx |
| Whisper large-v3-turbo | 809M | 2024-10-01 | 99 | 8.75 | 4.38 | 9850 (1.1×) | 4401 / 1101 | no | MIT | whisper.cpp, CTranslate2, MLX, WhisperKit, transcribe.cpp, sherpa-onnx, ORT |
| TheStage thewhisper-large-v3-turbo (fine-tune) | 809M | 2025-10-27 | 39 | 5.65 | n/a | ≈turbo `[G]` | — | no | CC-BY-4.0 | CoreML (vendor); GGUF conversion unverified |
| Whisper large-v3 | 1.55B | 2023-11 | 99 | 8.24 | 4.03 | 13597 (0.8×) | 6602 / 1674 | no | Apache-2.0 | as turbo |
| distil-large-v3.5 | 756M | 2025 | en | n/a (long-form avg row only) | n/a | — | — | no | MIT | whisper.cpp, CT2 |
| SenseVoice Small | 234M | 2024-07 | 5 (zh/en/ja/ko/yue) | n/a | 7.14 | 531 (20.7×) | — | no | custom | sherpa-onnx, transcribe.cpp |
| Fun-ASR-MLT-Nano-2512 | 829M | 2025-12-15 | 31 | n/a | 5.02 | — | — | no | custom ("other") | sherpa-onnx, transcribe.cpp |
| GigaAM-Multilingual-v2 | 776M | 2026-11-26 | 21 | 7.44 | 4.52 | 1229 (8.9×) | — | no | MIT | transformers, transcribe.cpp |
| MOSS-Transcribe-Diarize | 908M | 2026-05-19 | multi | 6.91 | 5.13 | — | — | no (diarizes) | Apache-2.0 | transformers, transcribe.cpp |
| NVIDIA Nemotron-3.5-Transcribe-30B-A4B | 33.7B MoE | 2026-10-07 | 40 | 6.13 | n/a | server-only | — | no | NVIDIA "other" | NeMo |
| Microsoft VibeVoice-ASR | 8.3B | 2026-03-02 | 51 | 9.54 | n/a | server-only | — | no | MIT | transformers |
| Google Gemma 4 E4B-it (audio) | 8.0B | 2026-03-02 | multi | 13.20 | n/a | — | — | no | Apache-2.0 | transformers, llama.cpp |
| Telegram TinyASR | ~30–38 MiB INT4 packs | 2026-12-17 | 75 | 15.07 | 7.8 (vendor) | 120× RT M5 Pro `[R-vendor]` | — | yes + 2nd pass | **GPL-3.0** | own Rust/C/WASM lib |
| Microsoft Phi-4-multimodal | 5.6B | 2025-02 | 8 | not on current OAL | — | — | — | no | MIT | transformers |

Notes:
- Leaderboard RTFx (GPU, H200 batch) for context `[R-OAL]`: Cohere 2 Nano 20,472; Granite 5.0 TurboCTC 21,435; Parakeet v3 6,322; Cohere 2 8,718; Whisper turbo 809; Qwen3-ASR-1.7B 836.
- VoiceCodeBench entity match (technical terms/code words, higher=better) `[R-OAL]`: Cohere 2 87.8, Nano 86.6, TranscribePsy2 87.3, Parakeet v3 77.7, Whisper turbo 83.1 (TheStage fine-tune 83.1), Qwen3-ASR-1.7B 86.6, Granite TurboCTC 58.0. Relevant for developer dictation.
- MIT-licensed VoiceFlow cannot bundle GPL (TinyASR) or AGPL (ribbon-1) code; treat as excluded. NVIDIA Open Model License and OpenMDW-1.1 allow commercial use `[R-vendor]`; CC-BY needs attribution.
- Tiny English models new on OAL in Nov 2026 with no portable runtime yet: SpeedASR-v1-65M (Apache-2.0, 7.38), VoxNexus-ASR-en-24M (licence "other", 8.38), Earlybird-29M (MIT, Moonshine-streaming fine-tune, arXiv 2611.14421). Watch list only.

### 1b. Multilingual accuracy (non-English)

| Model | FLEURS avg, 7–8 EU langs (de es fr it pt nl pl ru) `[R-tc]` | FLEURS 14-lang avg `[R-vendor Cohere]` | OAL multilingual avg ER (15 langs, coverage) `[R-OAL]` |
|---|---|---|---|
| Cohere Transcribe 2 | 3.38 | 2.99 | 3.57 (10/15) |
| Cohere Transcribe 2 Nano | 4.39 | 4.51 | 5.16 (10/15) |
| Whisper large-v3 | 4.21 | 5.31 | 16.26 (15/15, Armenian/Urdu outliers) |
| Whisper large-v3-turbo | 4.73 | 4.58 (TheStage FT) | 15.52 (14/15) |
| Parakeet TDT v3 | 5.47 | — | — |
| Canary 1B v2 | 5.16 | — | — |
| Qwen3-ASR 1.7B | 5.66 | 6.83 | 7.24 (12/15) |
| Nemotron 3.5 ASR streaming | 10.68 | — | — |
| Cloud: Gemini transcribe-1 / gpt-transcribe / Azure 09-2026 | — | — | 5.48 / 7.53 / 4.59 |

---

## 2. Runtimes

Health = latest release `[M]` (GitHub API / crates.io / npm / PyPI, 2026-12-24).

| Runtime | Models | Bindings | Platforms / GPU | Latest release | Health / notes |
|---|---|---|---|---|---|
| **transcribe.cpp** (handy-computer) | 22 families, 60+ variants: Cohere 1/2, Parakeet (all), Nemotron streaming/unified, Canary, Qwen3-ASR, Granite 4/4.1/5, Whisper, Moonshine (+streaming), Voxtral, SenseVoice, Fun-ASR, GigaAM, MOSS; + Silero VAD, SAVA/Smart-Turn, Sortformer & Nemotron-3 diarization, VoxLingua lang-ID | C ABI; Rust `transcribe-cpp` 0.6.0; npm `transcribe-cpp` 0.6.0 (prebuilt per platform); PyPI 0.6.0; Swift. **No Go binding** (cgo on C API is possible) | Linux/macOS/Windows (x64, arm64); CPU (tinyBLAS), Metal, Vulkan, CUDA, HIP/ROCm; weights mmapped | v0.6.0 2026-12-07 (8 releases since 2026-10-04) | MIT, 2.3k★, repo created 2026-04-07. Every published GGUF WER-tested vs reference `[R-tc]`. Pre-1.0 ABI (breaking migrations 0.2, 0.4); effectively one team. Used by Handy. |
| **sherpa-onnx** (k2-fsa) | Broadest zoo: Parakeet/Canary (NeMo), Cohere 2, Qwen3-ASR, Fun-ASR-nano, Nemotron 3.5 streaming, Moonshine v2, SenseVoice, Whisper, Zipformer/Paraformer streaming, w2v-BERT CTC; VAD (Silero, TEN); diarization (pyannote-seg + embeddings, Nemotron-3); hotwords; TTS | C, C++, Python, Rust (`sherpa-onnx` 2.0.4), Node (`sherpa-onnx-node` 2.0.4, also WASM), Go (`sherpa-onnx-go` v1.13.8, 2026-09 — lags), C#, Java/Kotlin, Swift, Dart | All desktop + mobile; ONNX Runtime EPs: CPU, CUDA, TensorRT, CoreML, DirectML (Windows build flag), OpenVINO, NNAPI, QNN | v2.0.4 2026-12-09 | Apache-2.0, 16.8k★, very active. Native pkg 23–35 MB unpacked `[M]`. GPU story weaker than ggml on AMD/Intel Linux (no Vulkan EP). |
| **ONNX Runtime** (raw) | anything exported to ONNX | C/C++, Python, C#, Java, Node (`onnxruntime-node` 1.31.1, **293 MB unpacked** `[M]`), Rust `ort` 2.0.0-rc.15 (2026-10-19) | CPU; CUDA & WebGPU now separate "plugin EPs" (cuda v0.4.0 2026-11-14, webgpu v0.6.0 2026-11-16); CoreML; DirectML in "sustained engineering", new work goes to Windows ML `[R-2nd, MS docs]` | v1.32.0 2026-11-13 | Building your own pre/post-processing per model is the cost; prefer sherpa-onnx or transcribe-rs/parakeet-rs on top. |
| **whisper.cpp** (ggml-org) | Whisper family only (+ Silero VAD) | C; Go (official `bindings/go`, pseudo-version 2026-12-11); Rust `whisper-rs` 0.16.0 (2026-03-12, moved to Codeberg); Node (`@fugood/whisper.node` 1.2.0-rc.3 2026-12-01); Python (third-party) | CPU, Metal, CoreML (encoder), Vulkan, CUDA, SYCL, OpenVINO | v1.9.6 2026-11-23 | MIT, 56k★, healthy. Locks you into Whisper (slowest/hallucination-prone family). |
| **CTranslate2** / faster-whisper | Whisper (and NMT) | Python, C++ | CPU, CUDA only (no Metal/Vulkan) | CT2 v4.9.4 2026-12-17; **faster-whisper v1.2.1 2025-10-31** (no release in 14 months) | What v1 used; heavy Python stack; not recommended for v2. |
| **MLX** / mlx-audio | Whisper, Parakeet, Voxtral, others (mlx-community ports) | Python, Swift, Rust `mlx-rs` 0.34.0 | macOS Apple Silicon only | mlx v0.33.0 2026-12-18; mlx-audio v0.6.13 2026-12-21 | Mac-only; Python sidecar weight. |
| **WhisperKit** (Argmax) | Whisper (CoreML/ANE); SpeakerKit diarization; TTSKit | Swift | Apple only | v1.2.0 2026-12-18 | MIT. Warns macOS 27 Core ML policy: >1 GB models on M1–M3 may silently fall back to CPU `[R-vendor]`. |
| **FluidAudio** | Parakeet TDT v2/v3/unified, Cohere 03-2026 / 2 / 2 Nano, Silero VAD, diarization, custom vocab for TDT | Swift (CLI too) | Apple only; ANE | v0.18.8 2026-12-20 | Apache-2.0, 3.5k★, weekly releases. Cohere 2 Nano ~70 ms per 35 s window on ANE `[R-vendor]`. Best mac-native latency; needs Swift sidecar outside a Swift app. |
| **transcribe-rs** (cjpais) | ORT engines (Parakeet, Canary, Cohere, Moonshine, SenseVoice, GigaAM) + whisper.cpp | Rust | CPU; ORT CUDA/ROCm/DirectML/CoreML/WebGPU; whisper Metal/Vulkan/CUDA | crate 0.3.12 2026-10-02 | Handy's previous engine; Handy has since moved to transcribe-cpp (catalog comment: "Every model runs through transcribe-cpp"). Treat as superseded. |
| **parakeet-rs** (altunenes) | Parakeet TDT/CTC/unified, Nemotron streaming, Multitalker TDT, Sortformer/Nemotron-3 diarization, Cohere 2 | Rust | ORT (CPU/GPU EPs) and burn backend | v0.5.0 2026-12-08 | MIT, 430★, one maintainer. Has TurboBias hotwords (arXiv 2608.21343). |
| **earshot** (pyke) | VAD only | Rust, Python, C | CPU (SIMD) | 2.0.0 2026-11-28 | See §4. |

**Single runtime strategy.** transcribe.cpp covers every recommended model plus VAD, diarization and lang-ID, on
CPU/Metal/Vulkan/CUDA with first-party Rust, Node and Python bindings, so it works for Tauri, Electron and a Python
backend alike. For Wails/Go: cgo against its C ABI, or sherpa-onnx-go (lags ~3 months). Keep **sherpa-onnx** as the
named fallback: it runs the same models (Cohere 2, Parakeet, Nemotron, Qwen3-ASR) via ONNX, is older and more
widely used, and has Go/C# bindings; its weakness is no Vulkan GPU path. Mac-only boost later: FluidAudio (ANE) as an
optional sidecar.

---

## 3. Streaming / live partials for push-to-talk

| Option | Mechanism | Accuracy cost | Verdict for PTT |
|---|---|---|---|
| True streaming model (Nemotron 3.5 streaming, nemotron-speech-streaming-en, Moonshine v2 streaming, Voxtral Realtime, Kyutai) | cache-aware / causal encoder, emits tokens during speech | OAL: 11.09 / 7.47 / n.a. / 9.72 vs offline Nano 5.77 `[R-OAL]` | Worse final text. Use only if live captions are a product goal. |
| **Unified model** (parakeet-unified-en-0.6b, nemotron-labs-unified-asr-0.6b) | one checkpoint: chunked streaming for preview, full-attention offline for final (≤120 s) `[R-tc]` | final = offline quality (FLEURS-en 3.99) | Best way to get partials without a second model. Handy ranks it #1 default. |
| **VAD-segmented incremental offline** (recommended) | while key held, Silero cuts at pauses; each finished segment is decoded in background; on release decode only the tail | none (each segment is a full offline pass) `[G]` | Release-to-text latency ≈ time to decode the last segment (typically <3 s of audio → ~100–150 ms for Nano on 4750U CPU `[G]` from 20.8× RT). FluidAudio already does window reuse for Cohere 2 (`transcribeLong reuse`: 58 s final call 450 ms instead of 1.0 s `[R-vendor]`). |
| Batch on release (Handy-style) | decode whole clip after key-up | none | 30 s dictation: Nano ~1.8 s CPU / ~1.0 s Vulkan on 4750U; Parakeet v3 ~2.5 s / ~1.2 s `[R-tc, scaled from 35 s sample]`. Fine on Apple Silicon (Parakeet v3 35 s in 164 ms M4 Max Metal). |

Recommendation: incremental offline as the default latency trick (this is where v2 can beat Handy, which batches on
release), optional live preview via parakeet-unified-en for English. Context: Handy's catalog methodology assumes
30 s dictations and treats ≤1.5 s wait as "instant" `[M, Handy catalog.json]`.

---

## 4. VAD

| VAD | Latest | Size | Quality | Speed | Licence | Available in |
|---|---|---|---|---|---|---|
| **Silero VAD v6.3** | 2026-11-23 | ~1.2 MB (v6.2 F32 GGUF 1.2 MB `[R-tc]`) | v6.3: 160–256 ms pauses found 91% (was 82%), 96–128 ms 62% (was 38%), median end-of-speech delay 64 ms → ~0, fewer false positives; slightly stricter at same threshold `[R-vendor]` | 32 ms frames; RTF ~0.005 `[G]` | MIT | transcribe.cpp (v6.2 GGUF; v6.3 same I/O, conversion not yet confirmed), sherpa-onnx, whisper.cpp, ORT |
| **earshot 2.0.0** | 2026-11-28 | tiny, integer math | AUROC 0.93–0.94 vs Silero v6 0.94–0.95; FPR@80% recall 5.8–6.6% vs Silero 4.3–4.5% `[R-vendor]` | 16 ms frames; 20,000× RT, "106× faster than Silero" `[R-vendor]` | MIT/Apache (pyke) | Rust crate, Python, C. Handy's experimental VAD (v0.9.7). |
| TEN VAD | v1.0 2025-07-11 (stale) | small | AUROC 0.93 (per earshot table) | fast | Apache-2.0 **plus Agora non-compete clause** | sherpa-onnx, ten-vad-rs |
| SAVA (inworld) | 2026-11-14 | Q8_0 27 MB | end-of-turn + VAD role, 40 ms frames | 73× RT CPU `[R-tc]` | Apache-2.0 | transcribe.cpp |
| Smart Turn v3.2 (pipecat) | 2026-01 | Q8_0 10 MB | end-of-turn only | — | BSD-2 | transcribe.cpp |

Use in v2: (1) trim leading/trailing silence before decode (compute scales ~linearly with audio length for
encoder-heavy models `[G]`); (2) drop clips with no speech to avoid hallucinated text; (3) segment for incremental
decoding (§3); (4) segment long meeting audio. Ship Silero v6.3; consider earshot as a zero-cost always-on gate.

---

## 5. Meeting Mode: long-form + diarization

**Long-form.** Cohere 2 / Nano split >35 s audio at quiet points internally and rejoin, 512-token cap per piece,
word timestamps at 10 ms `[R-vendor, R-tc]`; Long-form 6-set WER 7.77 (2) / 8.20 (Nano) vs 14.07 for 03-2026
`[R-vendor]`. OAL long-form (Earnings21/22/CORAAL): Cohere 2 6.38/9.92/10.70, Nano 6.54/10.31/11.58, Parakeet v3
9.72/13.61/14.47, Whisper turbo 9.28/12.64/16.54 `[R-OAL]`. Parakeet-family is chunked-unbounded in transcribe.cpp.
Meeting mode is async so the full Cohere 2 (2B) is affordable here even on CPU (~4.5–5.6× RT on 4750U `[R-tc]`).

**Diarization options**

| Option | Speakers | Quality | Size | Licence | Runtime |
|---|---|---|---|---|---|
| **Nemotron-3-Diarization** (NVIDIA, 2026-09-01) | ≤8; streaming (≥80 ms, recommended ≥0.32 s) or offline (30.4 s buffer), unlimited length | DER 9.21% AMI-IHM, 9.78% NOTSOFAR `[R-tc]` | Q8_0 104 MB | OpenMDW-1.1 | NeMo, transcribe.cpp, sherpa-onnx, parakeet-rs |
| Streaming Sortformer 4spk v2.1 | ≤4 | DER 14.23% AMI-IHM `[R-tc]` | Q8_0 133 MB | NVIDIA "other" | same |
| pyannote community-1 (2025-09; lib 4.2.0 2026-12-03) | any | strong open baseline; Precision-3 (paid) claims up to 9% better in noise `[R-2nd]` | ~30 MB | CC-BY-4.0, gated on HF | Python/PyTorch; sherpa-onnx has ONNX pyannote-seg + embedding pipeline |
| pyannoteAI Precision-3 / Live-2 | any | commercial | — | API / on-prem | cloud |
| Multitalker Parakeet / Multitalker-TDT | 2+ overlapped | AMI cpWER 19.35 (streaming v1) `[R-tc]`; TDT v3 variant: 2-speaker overlap cpWER 36.7→4.4% LibriSpeechMix `[R-vendor parakeet-rs]` | 589–833 MB | NVIDIA / MIT ports | transcribe.cpp, parakeet-rs |
| MOSS-Transcribe-Diarize / VibeVoice-ASR | in-model | ASR+speaker tags in one pass | 0.9B / 8.3B | Apache / MIT | transformers (VibeVoice too heavy) |

**Use the stereo split (ADR 0001) as free 2-way separation.** L = local mic = "Me"; R = loopback = everyone
remote. Pipeline:
1. Silero VAD on each channel separately.
2. ASR each channel separately with word timestamps (no cross-talk mixing → also better WER on overlaps).
3. Diarize **R only** (Nemotron-3-Diarization) to split remote speakers; L is always "Me" (no model needed).
4. Merge words from both channels by timestamp into one transcript.
5. **Bleed guard** (`[G]`): without headphones the mic hears the speakers. Drop/merge an L segment when R has speech
   at the same time and L/R energy ratio is low (or text similarity is high). Optionally apply WebRTC-AEC style echo
   cancellation on L using R as reference before ASR.
Result: diarization only has to solve "who among remote participants", which is the hard part; the local/remote
boundary is exact.

---

## 6. Optional cloud STT

Prices from vendor pricing pages fetched 2026-12-24 unless flagged. Latency not measured (none publish comparable PTT
round-trip numbers); WER = OAL 9-set avg `[R-OAL]`.

| Provider / model | Batch price | Streaming price | Biasing | OAL avg | Notes |
|---|---|---|---|---|---|
| Groq `whisper-large-v3-turbo` | **$0.04/h** | — | Whisper prompt | 8.75 (open weights score) | `whisper-large-v3` $0.111/h; 100 MB max file; min 10 s billed `[R-2nd]` |
| OpenAI `gpt-transcribe` | $0.0045/min ($0.27/h) | `gpt-live-transcribe` $0.017/min ($1.02/h) | prompt | 6.80 | `gpt-4o-mini-transcribe` ~$0.003/min (retiring 2027-02-26 `[R-2nd]`); whisper $0.006/min |
| Deepgram Nova-3 | $0.0043/min ($0.26/h) | $0.0048/min promo (list $0.0077); Flux EN $0.0065/min | keyterm +$0.0013/min | not listed | diarization free on batch |
| ElevenLabs Scribe v3 (2026-11-10 `[R-2nd]`) | $0.20/h | v3 Live $0.22/h | keyterm +$0.05/h | Scribe v2: 5.93 (v3 not yet listed; Cohere's run on 7 sets: 5.38 `[R-vendor Cohere]`) | silence billed `[R-2nd]` |
| AssemblyAI STT-3.7 | $0.21/h | Realtime $0.30/h | keyterms +$0.05/h (1,000 terms); included in realtime | 5.41 | diarization +$0.02/h |
| Mistral Voxtral Mini Transcribe 3 / Small Transcribe 3 | $0.0035/min ($0.21/h) / $0.004/min ($0.24/h) | not stated | context biasing | 5.93 / 5.89 | diarization; public preview |
| Microsoft MAI-Transcribe-2.5 (2026-12-03) | $0.10/h `[R-2nd]` (promo vs list disputed) | — | up to 10,000 keywords `[R-2nd]` | 4.81 on 7 public sets (Cohere's run `[R-vendor]`) | Foundry / OpenRouter |
| Google `gemini-transcribe-1` | not verified | — | — | 6.59 | multilingual leader on OAL (5.48 avg ER) |
| Top of OAL (APIs) | — | — | — | yoob ASR Pro v1 4.47, Zoom Scribe v2.1 Pro 4.87 | niche vendors |

Take: local Cohere 2 (4.97) already matches or beats every mainstream cloud API on OAL English. Cloud is worth
offering for long-tail languages, weak hardware, or users who want it; Groq is ~5× cheaper than anyone else but
serves only Whisper. Implement one OpenAI-compatible `/audio/transcriptions` client (Groq, OpenAI, Mistral and
vLLM-served Cohere all speak it) plus optional ElevenLabs/Deepgram/AssemblyAI adapters.

---

## 7. Custom vocabulary / personal dictionary

| Model family | Mechanism | Where available |
|---|---|---|
| Whisper | `initial_prompt` / prompt tokens (soft, ~224 tokens); transcript prefix | whisper.cpp, transcribe.cpp (`vocabulary`, `prompt`, `prefix`), WhisperKit (`promptTokens`, fixed in 1.1.0/1.2.0) |
| Parakeet TDT/RNNT | decode-time phrase boosting: Aho-Corasick over tokens, +3.0 logit per matched piece, cannot create words on silence; bit-exact with no terms; offline only, CTC heads not yet `[R-tc docs/prompting.md]` | transcribe.cpp; sherpa-onnx hotwords (modified_beam_search; TDT fix in v2.0.2); parakeet-rs TurboBias (also Nemotron streaming, unified, multitalker); FluidAudio `setCustomVocabulary` (v0.18.7) ; NeMo GPU-PB |
| Qwen3-ASR | context prompt + vocabulary | transcribe.cpp, transformers |
| Granite 4.x, Fun-ASR-Nano, MOSS | vocabulary in prompt | transcribe.cpp |
| Canary | prefix only | transcribe.cpp |
| **Cohere Transcribe 2 / Nano** | **none** (prompt slot only sets language and style) | — |
| Zipformer/streaming transducers | hotwords + boosting score | sherpa-onnx |
| Cloud | keyterm prompting (Deepgram, ElevenLabs, AssemblyAI), context biasing (Mistral), keywords (MAI) | APIs |

Design for v2 (`[G]`): a model-agnostic dictionary layer with two stages: (a) pass terms to the engine when
`transcribe_model_supports(VOCABULARY)` is true (Parakeet, Whisper, Qwen3); (b) always run a post-ASR corrector:
case-insensitive + phonetic (Double Metaphone) + edit-distance match of n-grams against dictionary terms, plus
user "replace X → Y" rules; optional LLM cleanup pass already planned for v2. Stage (b) is what makes Cohere 2 Nano
usable as default despite no biasing. Expose "Prefer dictionary accuracy" to switch the default to the Parakeet-v3
family.

---

## 8. Download sizes (GGUF, transcribe.cpp / handy-computer repos) `[R-tc]`

| Model | Q4_K_M | Q8_0 | Role |
|---|---|---|---|
| Cohere Transcribe 2 Nano | 319 MB | 503 MB | default |
| Cohere Transcribe 2 | 1,340 MB | 2,243 MB | max accuracy / meeting |
| Parakeet TDT 0.6B v3 | 463 MB | 705 MB | EU-25 + dictionary |
| parakeet-unified-en-0.6b | 455 MB | 698 MB | English + live preview |
| parakeet-tdt_ctc-110m | 86 MB | 129 MB | low-end EN |
| Moonshine streaming tiny / small / medium | — | 48 / 189 / 282 MB | ultra-low-end EN |
| Nemotron 3.5 ASR streaming | 473 MB | 716 MB | streaming, 40 locales |
| Granite 5.0 470M TurboCTC | 266 MB | 482 MB | fast 7-lang |
| Qwen3-ASR 0.6B / 1.7B | 562 / 1,259 MB | 811 / 2,084 MB | 30 langs, prompt biasing |
| Whisper large-v3-turbo | 511 MB | 845 MB | long-tail languages |
| Whisper small | 164 MB | 257 MB | legacy |
| Nemotron-3-Diarization | — | 104 MB | meeting diarization |
| Sortformer 4spk v2.1 | — | 133 MB | alt diarization |
| Silero VAD v6.2 | — | 1.2 MB (F32) | VAD |
| VoxLingua107 lang-ID | — | 25.5 MB | language detection for models without it |

---

## 9. Newest relevant releases (Oct–Dec 2026)

| Date | Release | Why it matters |
|---|---|---|
| 2026-12-23 | OAL v1.21.0 (adds tr/pl/ne/ko multilingual) | current leaderboard used here |
| 2026-12-23 / 12-17 | dots.scribe-mini (2.3B, Qwen3-ASR base) / dots.scribe (31.7B) | Apache-2.0; 2 langs; not evaluated |
| 2026-12-21 | mlx-audio v0.6.13 | Mac MLX path |
| 2026-12-20 | FluidAudio v0.18.8 | Cohere 2 on ANE, window reuse |
| 2026-12-18 | WhisperKit v1.2.0; mlx v0.33.0 | Apple runtimes |
| 2026-12-17 | Telegram TinyASR (GPL-3.0, 75 langs, ~30–38 MiB) | tiny on-device; licence excludes bundling |
| 2026-12-17 | CTranslate2 v4.9.4 | v1's runtime still maintained |
| 2026-12-09 | sherpa-onnx v2.0.4 | fallback runtime |
| 2026-12-08 | parakeet-rs v0.5.0 (Cohere 2, TurboBias hotwords) | Rust alt |
| 2026-12-07 | transcribe.cpp v0.6.0; Handy v0.10.3 ("Cohere 2.0 is out") | chosen runtime; competitor |
| 2026-12-07 | OpenWhispr ribbon-1 (AGPL) | competitor's own dictation model |
| 2026-12-04 | **Cohere Transcribe 2 + 2 Nano** (Apache-2.0) | new open SOTA; default pick |
| 2026-12-03 | Microsoft MAI-Transcribe-2.5 (cloud); pyannote.audio 4.2.0 | cloud option; diarization lib |
| 2026-12-01 | qvac TranscribePsy2-0.6B (Apache-2.0, Parakeet v3 FT, OAL 5.88) | drop-in Parakeet upgrade |
| 2026-11-28 | earshot 2.0.0 | Rust VAD |
| 2026-11-26 | GigaAM-v4, GigaAM-Multilingual-v2 (MIT) | Russian/21 langs |
| 2026-11-23 | Silero VAD v6.3; whisper.cpp v1.9.6 | VAD pick |
| 2026-11-14 | inworld SAVA (turn/VAD) | end-of-turn |
| 2026-11-13 | ONNX Runtime 1.32.0 (CUDA/WebGPU as plugin EPs) | ORT packaging change |
| 2026-11-10 | ElevenLabs Scribe v3 / v3 Live `[R-2nd]` | cloud |
| 2026-10-30 | FluidVoice fluid-speech-pro (Parakeet v3 FT) | competitor model |
| 2026-10-21 / 10-07 | Granite Speech 5.0 TurboCTC multilingual / Granite Speech 5.0 2B | fast CTC |
| 2026-10-07 | NVIDIA Nemotron-3.5-Transcribe-30B-A4B | server-class only |

---

## 10. Risks and what is unverified

- All latency numbers are transcribe.cpp's own benchmarks on 4 machines; no Windows/NVIDIA-dGPU or Intel numbers. Re-measure on target hardware before locking the default (one afternoon with `transcribe-cli`).
- Cohere 2 is 20 days old; its GGUF/ONNX ports are newer still. FluidAudio found an fp16 `pow` bug on some ANEs (fixed v0.18.7) — expect more port bugs. Keep Parakeet v3 as a tested fallback.
- transcribe.cpp is pre-1.0 and maintained mainly by the Handy team; pin versions, keep sherpa-onnx path viable.
- OAL 9-set averages include two private sets; vendor tables (Cohere, Microsoft) quote different leaderboard versions (v1.18.0 vs v1.21.0).
- Second-hand only: Groq 10 s minimum billing, OpenAI mini-transcribe retirement date, Scribe v3 launch date, MAI-Transcribe-2.5 price status, pyannote Precision-3/Live-2 details, Moonshine v2 per-model latencies.
- GGUF conversions of TranscribePsy2-0.6B and TheStage whisper-turbo for transcribe.cpp are assumed possible (same architectures), not verified.
- Silero v6.3 in transcribe.cpp: catalog ships v6.2; v6.3 is I/O-compatible per Silero but not yet converted there.

---

## Sources (accessed 2026-12-24)

- Open ASR Leaderboard app (config v1.21.0, 2026-12-23): https://huggingface.co/spaces/hf-audio/open_asr_leaderboard (data via https://hf-audio-open-asr-leaderboard.hf.space/config)
- transcribe.cpp repo/README/docs (v0.6.0, 2026-12-07): https://github.com/handy-computer/transcribe.cpp ; catalog: https://github.com/handy-computer/transcribe.cpp/releases/latest/download/catalog.db ; prompting: https://github.com/handy-computer/transcribe.cpp/blob/main/docs/prompting.md ; VAD/diarize docs in `docs/`
- npm `transcribe-cpp` 0.6.0 and `@transcribe-cpp/*` sizes: https://registry.npmjs.org/transcribe-cpp ; crate: https://crates.io/crates/transcribe-cpp
- Handy v0.10.3 (2026-12-07) and catalog/ranking: https://github.com/cjpais/Handy/releases ; https://github.com/cjpais/Handy/blob/main/src-tauri/src/catalog/mod.rs ; https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml
- transcribe-rs README / crate 0.3.12 (2026-10-02): https://github.com/cjpais/transcribe-rs
- Cohere Transcribe 2 card (2026-12-04): https://huggingface.co/CohereLabs/cohere-transcribe-2.0 ; Nano: https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano ; tech report: https://cohere.com/research/papers/cohere-transcribe-2-0-robust-speech-recognition-with-timestamps-2026-12-07
- NVIDIA cards: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3 , https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2 , https://huggingface.co/nvidia/parakeet-unified-en-0.6b , https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b , https://huggingface.co/nvidia/nemotron-labs-unified-asr-0.6b , https://huggingface.co/nvidia/Nemotron-3-Diarization , https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1 , https://huggingface.co/nvidia/canary-1b-v2 , https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Transcribe-30B-A4B
- IBM: https://huggingface.co/ibm-granite/granite-speech-5.0-470m-turboctc , https://huggingface.co/ibm-granite/granite-speech-5.0-2b
- Qwen: https://huggingface.co/Qwen/Qwen3-ASR-1.7B ; Mistral: https://huggingface.co/mistralai/Voxtral-Mini-4B-Realtime-2602 ; Kyutai: https://huggingface.co/kyutai/stt-1b-en_fr ; Moonshine v2 paper: https://arxiv.org/abs/2602.12241
- Fine-tunes: https://huggingface.co/qvac/TranscribePsy2-0.6B , https://huggingface.co/OpenWhispr/ribbon-1 , https://huggingface.co/FluidVoice-Labs/fluid-speech-pro , https://huggingface.co/TheStageAI/thewhisper-large-v3-turbo , https://huggingface.co/moondream/parakeet-ultra
- Telegram TinyASR (2026-12-17): https://huggingface.co/TelegramMessenger/TinyASR
- HF model metadata (dates, licences): https://huggingface.co/api/models/<id> ; trending ASR list: https://huggingface.co/api/models?pipeline_tag=automatic-speech-recognition&sort=trendingScore
- Releases: https://github.com/ggml-org/whisper.cpp/releases (v1.9.6 2026-11-23); https://github.com/k2-fsa/sherpa-onnx/releases (v2.0.4 2026-12-09); https://github.com/microsoft/onnxruntime/releases (v1.32.0 2026-11-13); https://github.com/OpenNMT/CTranslate2/releases (v4.9.4); https://github.com/SYSTRAN/faster-whisper/releases (v1.2.1 2025-10-31); https://github.com/ml-explore/mlx/releases (v0.33.0); https://github.com/Blaizzy/mlx-audio/releases (v0.6.13); https://github.com/argmaxinc/WhisperKit/releases (v1.2.0); https://github.com/FluidInference/FluidAudio/releases (v0.18.8); https://github.com/altunenes/parakeet-rs/releases (v0.5.0); https://github.com/pykeio/ort/releases (2.0.0-rc.15)
- VAD: https://github.com/snakers4/silero-vad/releases/tag/v6.3 (2026-11-23); https://github.com/pykeio/earshot (2.0.0, 2026-11-28); https://github.com/TEN-framework/ten-vad/blob/main/LICENSE
- Diarization: https://github.com/pyannote/pyannote-audio/releases (4.2.0, 2026-12-03); https://www.pyannote.ai/blog/precision-3 `[R-2nd dates]`; https://www.pyannote.ai/blog/community-1
- DirectML status: https://github.com/microsoft/DirectML ; https://learn.microsoft.com/en-us/windows/ai/directml/dml
- Cloud pricing: https://console.groq.com/docs/models ; https://developers.openai.com/api/docs/pricing ; https://deepgram.com/pricing ; https://elevenlabs.io/pricing/api ; https://www.assemblyai.com/pricing ; https://docs.mistral.ai/models/voxtral-mini-transcribe-3-0 ; https://docs.mistral.ai/models/voxtral-small-transcribe-3-0
- Second-hand: Scribe v3 launch https://www.datastudios.org/post/elevenlabs-scribe-v3-live-speech-to-text-27-percent-fewer-errors-0-20-per-hour ; MAI-Transcribe-2.5 https://explainx.ai/blog/microsoft-mai-transcribe-2-5-speech-api-december-2026 ; OpenAI gpt-transcribe launch/retirement https://transcribe.so/blog/whisper-api-pricing-2026 ; Groq min billing https://www.eesel.ai/blog/groq-pricing

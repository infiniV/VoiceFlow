# 07 - Competitors and the "flow" feature set (AI cleanup + learning loop)

Worker 7 of 7. Researched 2026-12-24. Every claim carries a source tag `[n]`; the source list
is at the end with URLs and dates. "Vendor" means the number is the vendor's own and was not
reproduced here. Nothing in this report was benchmarked locally (I was limited to writing this one file, so I did not pull model weights).

## 0. Summary

- Handy is now large (43.7k stars) and says it is "roughly feature complete". Its maintainer
  expects few new features from here and will focus on polish and stability [H1]. It already has a live streaming overlay, 31
  curated local models, file transcription, custom words with STT biasing, and BYOK LLM
  post-processing [H2][H3][H4]. It does not learn from corrections, has no per-app styles
  except through a user-written hook script, no voice edit of selected text, and no meetings [H3][H5].
- Wispr Flow is the reference for "gets better with use". It auto-adds a word to the dictionary
  when you fix its spelling. Its in-house STT (Canto) is post-trained to use that personal
  context. Wispr tracks **Dictation Edit Rate**, which fell 13% on desktop after Canto-1 [W2][W3][W4].
  Wispr launched on **Linux on 2026-12-16** (x86-64, Wayland and X11), so Linux alone no longer
  sets VoiceFlow apart. Wispr is still cloud-only and costs $12-15/month [W1][W5].
- Open-source rivals moved fast in H2 2026. OpenWhispr (14.1k stars, MIT) and FluidVoice
  (13.8k, GPL-3.0) both ship **local cleanup models fine-tuned for dictation**. Hex
  (anomalyco, 11.7k, MIT, created 2026-07) ships per-app output pipelines [O1][O2][F1][X1].
  Superwhisper's S1-mini (0.6B, Apache-2.0 plus a naming clause) is a drop-in local cleanup model [S2].
- Recommended v2.0.0 learning loop: start with the explicit paths (edit in history, a "fix last"
  hotkey, add a word from the overlay). Turn each into word-aligned substitution pairs. Feed
  them three ways: (1) STT vocabulary biasing, (2) deterministic replacement rules, (3) LLM
  prompt context. Measure the edit rate between pasted and final text. Passive observation of
  the focused field (AX/UIA/AT-SPI) should ship as an opt-in later layer.
- Recommended LLM defaults:
  - Always on, local, ~0 ms: deterministic rules.
  - Opt-in local cleanup, auto-offered only when a GPU or Metal is present: S1-mini for English,
    Qwen3.5-2B for other languages. Vendor-reported latency is 50-380 ms on Apple Silicon; on a
    CPU alone it is 1-3 s.
  - BYOK cloud: Groq `openai/gpt-oss-20b` (1,000 tok/s, about $0.14 per 1k dictations) or
    `claude-haiku-5-5` (about $0.11 per 1k).

## 1. Handy deep dive (cjpais/Handy)

**Repo state (gh api, 2026-12-24) [H0]:** 43,722 stars, 4,248 forks, 212 open issues, MIT,
created 2025-02-13, last push 2026-12-22. It has 691 Discussions, which is where feature
requests go [H6]. Growth signals: the v0.10.3 assets (released 2026-12-07) were downloaded
79,431 times for the macOS arm64 dmg, 64,118 times for the Windows x64 setup, 9,710 for the
amd64 deb and 6,287 for the AppImage. The updater manifest `latest.json` was fetched 637,031
times; those are update checks, not unique users [H7]. I could not get a star history: the
stargazer timestamp API returned 404.

**Releases in the last 3 months [H1]:**
| Version | Date | Highlights |
|---|---|---|
| v0.9.8 | 2026-10-03 | Filler-removal fixes, Chinese script selector, no recording without a usable model |
| v0.10.0 | 2026-11-02 | "Roughly feature complete... shouldn't expect too many new features." File transcription into history, auto language detection for all models, new onboarding. Custom words go through the transcribe.cpp vocabulary API. VAD long-form chunking. ONNX removed (GGUF only). Anthropic API format for custom post-processing. Transcription hook |
| v0.10.1 | 2026-11-14 | ~25 fixes: Linux paste-tool fallback chain, Shift+Insert as the Linux default paste, warning for elevated Windows windows, drops transcripts that are only custom words read back, silence detection |
| v0.10.2 | 2026-11-24 | macOS onboarding permission fix, Thai and Hungarian |
| v0.10.3 | 2026-12-07 | Cohere Transcribe 2, CoreAudio mute, WASAPI buffer fallback, OpenBLAS dropped |

**Features (README plus settings.rs on main) [H2][H3]:**
- Activation: hold or toggle shortcuts, CLI remote control (`--toggle-transcription`,
  `--toggle-post-process`), and a separate "transcribe with post-process" binding.
- Overlay styles: `None | Minimal | Live`. Live shows streaming text for streaming models and
  has been there since about v0.9.0 (PR #1597, 2026-07) [H3][H8]. Streaming partials are
  therefore **parity with Handy, not a differentiator**.
- Paste methods: `CtrlV | Direct | ShiftInsert | CtrlShiftV | ExternalScript | None`, plus
  clipboard restore, an auto-submit key, configurable paste delays and a typing-tool choice.
- Text processing: filler-word removal with a custom list, custom words and a Chinese script
  option. Custom words are used two ways: (a) STT vocabulary biasing, (b) post-hoc fuzzy
  replacement using Levenshtein plus Soundex with a threshold of 0.18 [H3][H9].
- LLM post-processing is **off by default**. BYOK providers: OpenAI, Z.ai, OpenRouter,
  Anthropic, Groq, Cerebras, AWS Bedrock (Mantle), Apple Intelligence (macOS), and "custom"
  (default `http://localhost:11434/v1`, i.e. Ollama). The prompt is a single template with
  `${output}` [H3].
- Transcription hook (macOS and Linux): an executable rewrites text before paste. It is the
  only route to per-app behaviour [H2].
- Models: 84 catalog entries, 31 curated, all run through Handy's own transcribe.cpp (ggml,
  Metal/Vulkan/CUDA/CPU) [H4][T1]. Curated families include Cohere Transcribe 2 (2.1B, 14 languages)
  and 2 Nano (456M), Parakeet TDT v2/v3, Parakeet Unified EN (the English "best" and "fast" pick),
  Nemotron 3.5 streaming (638M, ~32 locales), Voxtral Mini 4B Realtime, Qwen3-ASR 0.6B and 1.7B
  (the "accurate" pick), Canary, Granite Speech, Fun-ASR, SenseVoice, GigaAM, MedASR, and Whisper
  small/medium/large-v3/turbo [H4].
- Other: history with retention settings, mute while recording, AirPods mode, VAD (Silero),
  language detection limited to the user's spoken languages, translate-to-English, i18n
  (many locales), Raycast extension.

**Top 15 open issues by reactions (gh search, 2026-12-24) [H5]:**
| # | Reactions | Comments | Title |
|---|---|---|---|
| 102 | 13 | 45 | Keyboard shortcut not working, Ubuntu 22.04 |
| 2546 | 9 | 22 | macOS 26: Handy missing from Accessibility, onboarding stuck |
| 2230 | 9 | 4 | Follow OS keyboard layout for transcription language / translate |
| 502 | 9 | 94 | Pastes clipboard instead of spoken text |
| 2727 | 6 | 2 | Accessibility "Allow" does nothing on macOS 27.3 |
| 998 | 4 | 11 | Mute while recording fails with USB audio interface |
| 642 | 4 | 15 | Muting system audio is delayed |
| 1281 | 3 | 10 | System freeze when Accessibility is revoked while running |
| 2387 | 3 | 1 | Linux Bluetooth mic stalls on A2DP to HFP switch |
| 2072 | 2 | 0 | Wayland: keep temp pastes out of clipboard history (`wl-copy --sensitive`) |
| 2051 | 2 | 7 | Held modifiers get sent together with Ctrl+V |
| 1384 | 2 | 1 | [Security] Asset protocol scope allows reading arbitrary files |
| 1742 | 2 | 7 | Auto-paste fails on GNOME 50.1 Wayland (ext-data-control) |
| 2639 | 2 | 0 | Can't grant microphone permission |
| 1262 | 1 | 4 | Data loss when editing history limit / auto-delete |

**Top feature requests (Discussions, ranked by upvotes, all 691 scanned) [H6]:** upload an
audio file (62, since shipped), share post-processing prompts (27), transcript post-processing
(22, 47 comments), Android (21), Voxtral Transcribe V2 (21), Superwhisper S1-mini as a local
post-processing model (15), a "paste most recent transcript" hotkey (12), **Meeting Mode** (11),
per-hotkey language/model override (10), limiting autodetect to a set of languages (10),
type-as-you-talk (9).

**Weaknesses VoiceFlow v2 can exploit:**
1. No learning loop. Custom words are manual only, and there is no history-edit, auto-learn or
   metric [H3].
2. Cleanup is bring-your-own and off by default. There is no bundled local cleanup model, and
   S1-mini is still a request [H3][H6]. A single global prompt; per-app behaviour only through
   a shell hook.
3. No meetings or system-audio capture. The maintainer's stance is "one tool, one job" [H2][H6].
4. Platform friction dominates the issue tracker:
   - macOS permission onboarding (#2546, #2727, #1281)
   - Linux hotkeys and paste on Wayland/GNOME (#102, #1742)
   - The Linux overlay is off by default because it steals focus [H2]
   - Clipboard races (#502)
5. Small team; near-term work goes to stability, not features [H1].

Handy is strong on install size: 14 MB dmg, 16 MB Windows setup, 33 MB deb [H7]. VoiceFlow
v1.6.2 is 146 MB on Windows and 868-925 MB on Linux (gh release, 2026-06-11). v2 has to close
this gap or lose on first impressions.

## 2. Wispr Flow (late 2026) and the field

**Wispr Flow:**
- **Pricing [W1]:** Free (limited words per week), Pro $15/month or $12/month annual, Growth
  $23-33/seat, Enterprise custom.
- **Platforms [W1][W5]:** Mac, Windows, Linux (since 2026-12-16; x86-64 only; GNOME, KDE,
  Cinnamon, Hyprland, XFCE; Wayland and X11), iPhone/iPad, Android. A `wispr-flow` CLI toggle.
  Terminal-aware paste with clipboard restore. Detects Codex and Claude Code in terminals and
  splits long dictations.
- **Dictionary [W2]:**
  - Manual entries, plus "correct a misspelling" rules: whole-word, case-insensitive, literal
    replacement, one rule per word.
  - Each dictation carries up to 200 entries from each of four lists: personal and team
    corrections, personal and team snippets.
  - Import of up to 1,000 items.
  - Auto-learn: correcting a single word's spelling after dictation adds it to an
    "Auto-learned" tab. The setting is "Auto-add to Dictionary". This comes from a
    community guide and Wispr's help search snippet, and is not on the fetched docs page [W2b].
- **Canto STT [W3][W4]:**
  - Canto-1 (2026-09-03) replaced a "run several recognizers and pick the best" setup. It
    uses personal context from corrections and the dictionary. Dictations slower than 1 s fell
    54% on desktop. Dictation Edit Rate fell 13% on desktop.
  - Canto-2 (2026-11-24): error rate across 14 languages 9.9% to 6.3%. "Recovers hard names
    and terms accurately nearly 7 of 10 times."
- **Latency budget [W6][W7]:** under 700 ms from end of speech to text at p99. The LLM gets
  about 200-250 ms for 100+ tokens. The cleanup model was a fine-tuned Llama on Baseten
  TensorRT-LLM (2025).
- **Styles [W8]:** formatting by app category (personal messaging, work messaging, email,
  other), each set to Formal, Casual, Very Casual or Excited. Covers capitalisation,
  punctuation and spacing only. Desktop, English.
- **Context Awareness [W9]:** on by default. Sends textbox contents and a screenshot. Captured
  text is cleared when the dictation ends.
- **Command Mode [W9]:** a held shortcut plus a spoken instruction edits the selected text or
  the current textbox. Pro only, off by default under Experimental.
- **Whisper mode:** only mentioned in marketing; no help article found (unverified).
- **Notetaker:** meetings with summaries, MCP, meeting search across Slack, Gmail and Notion
  [W1][W10].

**Feature matrix** (Y yes, N no, ? unverified, ~ partial). "Learns" means it learns from user
corrections automatically.

| App | Platforms | Local STT | Cleanup LLM | Learns | Per-app style | Voice edit / commands | Live text | Meetings | Price | OSS |
|---|---|---|---|---|---|---|---|---|---|---|
| Handy [H1-H4] | Win, mac, Linux | Y (31 curated) | BYOK cloud or Ollama; off by default | N | hook script only | N | Y | N | Free | MIT |
| Wispr Flow [W1-W9] | Win, mac, Linux, iOS, Android | N (cloud) | Y (cloud) | Y (auto-add, Canto) | Y (4 categories) | Command Mode (Pro) | ? | Y | $12-15/mo | N |
| Superwhisper [S1][S2] | mac, Win, iOS, Android; Linux reports conflict | Y (Whisper free; Parakeet, Cohere in Pro) | S1-mini local, plus cloud/BYOK | ? | Y (modes) | ~ | Y (realtime, Pro) | Y (macOS) | $8.49/mo, $84.99/yr, $249.99 lifetime | N |
| Aqua Voice [A1][A2] | mac, Win, iOS, Android | N (Avalon cloud) | Y | ? | custom instructions | voice commands (Max) | Realtime (Max) | Y | $10-12/mo Pro, $19-24 Max | N |
| VoiceInk [V1] | macOS 15+ | Y | local or cloud | N (manual dictionary) | Y (Power Mode by app/URL) | AI assistant | ? | N | paid signed build (price varies by source) | GPL-3 |
| MacWhisper [M1] | macOS | Y | ~ | N | N | N | N | file-first | about €64 one-time | N |
| OpenWhispr [O1][O2] | Win, mac, Linux | Y (Whisper, Parakeet, Cohere, Ribbon 1) | **local Text Edit 0.8B/2B/4B**, Qwen, Gemma, LFM, plus 9 cloud vendors | ? | Y (tone profiles) | assistant hotkey edits selection | ? | Y (diarization) | free local; 2k cloud words/wk free; paid cloud | MIT (app), AGPL (models) |
| FluidVoice [F1] | mac; Win beta; Linux early beta | Y (Fluid Speech Pro 0.63B) | **local Fluid 1.1** (600-750 MB) | ? | Y | Command and Edit Mode | Y | Y | Free | GPL-3 |
| Hex (anomalyco) [X1] | mac, Win, Linux | Y | optional OpenCode rewrite | N | Y (steps per app/site) | N | ? | N | Free | MIT |
| Monologue [MO1] | Apple (iOS, Mac?) | ? | Y | ? | modes | N | ? | N | $9.99/mo, $99.99/yr early-bird | N |
| Willow [WI1] | mac, Win, iPhone; Android unclear | Pro only (one source) | Y | claimed (3rd-party) | ? | ? | ? | Notetaker | $12-15/mo | N |
| VoiceFlow 1.6.2 | Win, mac, Linux | Y (faster-whisper) | meetings only | N | N | N | N | Y | Free | MIT |

Other 2026 open-source entrants: Murmure (AGPL, 1.2k stars, Parakeet plus Ollama), Voquill
(1.0k), FreeFlow (MIT, 3.2k) [X2].

Aqua's own benchmark reports end-of-speech-to-text latency of 965 ms for Aqua, 1,399 ms for
Wispr and 2,407 ms for Superwhisper (vendor, M3 Max) [A2]. Treat every vendor latency claim as
marketing.

## 3. The learning loop, made concrete

**Goal:** a correction the user makes once stops recurring. This is a retrieval and
personalisation loop, not gradient RL. The "reward" is a falling edit rate.

### 3a. Passive detection after paste (read the focused field)

| OS | API | Works well | Weak or blocked | Secure-field skip |
|---|---|---|---|---|
| macOS | AX: system-wide element, then `kAXFocusedUIElementAttribute`, `kAXValueAttribute`, `kAXSelectedTextRangeAttribute`. Uses the same Accessibility permission as paste | Cocoa and native apps | Chromium/Electron expose the tree only when an assistive technology is detected. Electron needs `AXManualAccessibility`. Forcing Chrome's `AXEnhancedUserInterface` breaks window positioning and animations [P1] | `AXSecureTextField` subrole |
| Windows | UI Automation: `GetFocusedElement`, then ValuePattern or TextPattern `DocumentRange.GetText` | Win32, WPF, UWP. Chromium has native UIA by default since Chrome 138 [P2] | Elevated apps (UIPI; Handy shows the same limit for paste [H2]). TextPattern is read-only [P3] | `IsPassword` |
| Linux | AT-SPI2 over D-Bus, `org.a11y.atspi.Text` (text, `CaretOffset`) [P4]. Independent of the display server, so it works on Wayland (inferred) | GTK3/GTK4 entries and text views, Qt | Chromium/Electron need accessibility switched on (verify per app). The GTK4 VTE terminal is not exposed through AccessKit [P4]. Terminals generally fail | `ROLE_PASSWORD_TEXT` |

**Procedure:** at paste, snapshot the field value and caret; locate the inserted span by diffing before and after. At settle (focus leaves the field, the next dictation, or 30 s), re-read the field and align the old span with the new text using word-level Levenshtein anchored on surrounding context. Discard if the anchors moved more than the span did, or the field changed by more than about 3x the span length: the user was writing, not correcting.

**Reliability:** good on native macOS and Windows controls, mixed in browsers and Electron, poor
in terminals and on Linux. Treat it as best-effort signal, never as the only path.

**Privacy:** read only the focused field and only inside the settle window; never read secure fields; keep a per-app deny list; keep only substitution pairs, never full field text; stay on the device; opt-in with a visible "learning" indicator. This contrasts with Wispr, which has Context Awareness on by default and sends textbox text
plus a screenshot to its cloud [W9].

### 3b. Explicit paths (ship first; work on every OS)

1. **Edit in history.** History entries become editable. Saving runs the same aligner on
   pasted versus edited text and produces correction pairs. This is the highest-precision
   signal.
2. **"Fix last dictation" hotkey.** Opens a small editor prefilled with the last pasted text.
   On Enter it learns and copies the result to the clipboard. An optional "replace in app" mode
   sends Undo then pastes; it is fragile and should be off by default. Hex already re-pastes
   the last dictation, and "paste most recent" is Handy's #7 request [X1][H6].
3. **Add a word from the overlay.** After paste, the overlay shows the transcript for about
   3 s. Clicking a word opens "Correct to..." and adds the entry.
4. **Toasts for auto-learned candidates:** "Learned 'Kubernetes' (was 'cooper net ease') - Undo".
   An "Auto-learned" tab mirrors Wispr's UX [W2b].

### 3c. How the dictionary feeds back

| Channel | Mechanism | Limits and notes |
|---|---|---|
| STT biasing, Whisper | `initial_prompt` and/or `hotwords` in faster-whisper. Both share one 223-token budget (`max_length // 2 - 1`), and hotwords are dropped when a prefix is set [C1]. In transcribe.cpp: `vocabulary` and `prompt` [T2] | Soft bias, first window only for long-form [T2]. Send the top-N terms ranked by app scope, recency and frequency. Test for prompt-term hallucination on short or silent clips (risk, unverified) |
| STT biasing, Parakeet/TDT | transcribe.cpp phrase boosting: an Aho-Corasick automaton over token ids with a +3.0 logit bonus. "Cannot invent speech on silence." Unrelated speech is unchanged. **Streaming runs ignore vocabulary; CTC heads unsupported** [T2]. sherpa-onnx hotwords need `modified_beam_search` [C2] | The streaming conflict suggests a design: live partials from the streaming pass, then a final offline re-decode with vocabulary on release |
| Deterministic rules | ReplacementRule applied after STT **and again after the LLM**, so the LLM cannot "fix" a learned spelling back. Fuzzy matching with Levenshtein plus phonetic keys, as Handy does [H9] | Whole-word, case-insensitive by default, like Wispr [W2]. Zero latency, fully deterministic |
| LLM context | Top-K relevant terms in the prompt, the app style, and 2-3 few-shot pairs from the user's own past corrections | Raises input tokens by about 100-200. Keep the static prefix first so it can be cached or KV-warmed |

### 3d. Smallest loop that measurably helps (v2.0.0)

1. Explicit paths (3b 1-3).
2. Word aligner.
3. Candidate to active promotion: promote after 2 occurrences, or 1 occurrence with user
   confirmation.
4. Feed through rules plus STT vocabulary.
5. Local metrics.

The LLM is not required for the loop to work. Passive AX observation comes in v2.1 as opt-in,
macOS and Windows first.

### 3e. Measurement

- **Edit rate (ER)** = word-level Levenshtein(pasted, final) / max(1, words(pasted)), per
  dictation with a known final (history edit, fix-last, or observed). This is Wispr's
  "Dictation Edit Rate" idea [W3].
- **Zero-edit rate** = share of observed dictations with ER = 0. OpenWhispr reports a
  "Zero-Edit Rate" metric for its models [O2].
- **Repeat-error rate** = how often a (heard, fixed) pair that is already in the dictionary
  shows up again. Target near 0 after learning. Wispr's term-recall claim, about 70%, is the
  bar for STT-level biasing alone [W4].
- **Offline replay (opt-in audio retention):**
  1. Keep the last N corrected dictations as a personal eval set.
  2. Re-run the pipeline with the dictionary on and off.
  3. Report the WER delta against the user's final text.
  4. Gate releases on no regression on a public set, e.g. a FLEURS subset; Handy's models repo
     uses FLEURS [T1].
- **Dashboard:** "Edits per 100 words: 4.1 to 1.7 this month". This visible proof of
  improvement is the product story.

### 3f. Data shapes

```ts
type DictionaryEntry = {
  id: string; term: string;                 // canonical written form, e.g. "Kubernetes"
  heardAs: string[];                        // observed misrecognitions, e.g. ["cooper net ease"]
  kind: "vocab" | "replacement" | "snippet";
  expansion?: string;                       // snippet body
  scope: { apps?: string[] };               // bundle id / exe name / WM_CLASS; empty = global
  source: "manual" | "history_edit" | "fix_last" | "overlay" | "observed" | "import";
  status: "candidate" | "active" | "rejected";
  sttBias: boolean; caseSensitive: boolean;
  hits: number; misses: number; createdAt: string; lastUsedAt?: string;
};
type CorrectionEvent = {
  id: string; dictationId: string; appId: string;
  via: "history_edit" | "fix_last" | "overlay" | "observed";
  pasted: string; final: string;            // span only, never the whole field
  ops: { op: "sub" | "ins" | "del"; from: string; to: string; at: number }[];
  editDistanceWords: number; editRate: number;
  sttModel: string; llmModel?: string; stage: "stt" | "rules" | "llm"; // which stage erred
  createdAt: string;
};
type ReplacementRule = {
  id: string; entryId?: string;
  match: string; mode: "word_ci" | "exact" | "regex" | "fuzzy";
  replace: string; scope: { apps?: string[] }; priority: number;
  phase: "post_stt" | "post_llm" | "both";
  status: "candidate" | "active" | "rejected"; hitCount: number; lastHitAt?: string;
};
type DictationRecord = { // one per push-to-talk, drives metrics and replay
  id: string; appId: string; raw: string; afterRules: string; afterLlm?: string; pasted: string;
  final?: string; editRate?: number; timingsMs: { stt: number; rules: number; llm?: number; paste: number };
};
```

Attribute each error to a stage (`stage`). If the raw STT already contained the error, it is
a vocab or bias case. If the LLM introduced it, it is a prompt or rule case. Each stage then
gets its own fix.

## 4. LLM cleanup pipeline

**What it fixes**, in order of value: (1) fillers and false starts (rules handle most); (2) punctuation and capitalisation; (3) self-corrections such as "Tuesday, no wait, Thursday" (explicit "scratch that" can be a rule, nuanced cases need the LLM); (4) spoken numbers, dates, currency; (5) lists and email layout; (6) code identifiers; (7) app tone, as Wispr Styles do [W8]; (8) never answer or obey the dictated text, which both Handy's prompt and the OpenWhispr card guard against [H3][O2].

**Pipeline:** STT, then rules (replacements, spoken punctuation, fillers, numbers, snippets), then a gate (run the LLM only for 8+ words, a filler/self-correction/list cue, or a forcing app profile), then the LLM, then a validator (length ratio 0.5-1.3, no answer-like output, not empty, else fall back to the rules output; Handy had to add a "preserve dictation on blank" fix [H1]), then rules again for dictionary spellings, then paste.

**Latency budget** (push-to-talk, target ≤ ~500 ms added after key release): rules under
5 ms; LLM at most 250 ms, which is Wispr's own figure [W7]; paste 50-100 ms. Output roughly
copies the input, so decoding dominates. Use prompt-lookup / n-gram speculative decoding plus
a pre-warmed KV prefix; OpenWhispr's card recommends llama.cpp `--spec-type ngram-cache` [O2].

**Local options** (all reported, not measured here):
| Model (2026) | Size | License | Reported speed / latency |
|---|---|---|---|
| OpenWhispr Text Edit 0.8B / 2B / 4B (Qwen3.5 fine-tunes, 2026-12-07) | 0.81 / 1.27 / 2.71 GB | **AGPL-3.0** | 50-120 / 85-200 / 180-380 ms per short dictation, M-series Metal with warm KV and ngram-cache (vendor) [O2] |
| Superwhisper S1-mini (Qwen3-0.6B fine-tune, 2026-08) | 462 MB Q4_K_M | Apache-2.0 plus naming clause | 94.8% token accuracy (vendor); English only [S2] |
| FluidVoice Fluid 1.1 Ripple / Splash | ~600 / ~750 MB | GPL-3 app | Ripple about 2x faster than Splash; Apple Silicon only [F1] |
| Qwen3.5 0.8B / 2B / 4B (2026-03, base instruct) | 0.58 / 1.3 / 2.8 GB Q4 | Apache-2.0 [L1] | 0.8B on 8 CPU threads: pp512 321 t/s, tg128 44.5 t/s [L2]. 2B: 181 t/s llama.cpp GPU, ~50 t/s browser CPU. 4B Q4_K_M on Radeon 780M: 24.8 tg / 529 pp [L3] |
| LFM2.5 1.2B (Liquid) | ~0.73 GB | Liquid license (check) | 116 t/s decode, 2,975 t/s prefill on a Ryzen AI 9 HX 370 CPU, Q4_0 (vendor) [L4] |
| Gemma 4 E2B / E4B (2026-04-02) | 3.4 / 5.2 GB QAT | Apache-2.0 [L5] | No dictation numbers found |

**Arithmetic:** 100 output tokens at about 45 t/s (CPU, 0.8B) is about 2.2 s. At about 116 t/s
(LFM2.5 CPU) it is about 0.9 s. On a mid GPU at 180-370 t/s it is 0.3-0.55 s.
**Conclusion:** local cleanup fits under 500 ms only on Apple Silicon or a discrete GPU with a
model of 2B or less. CPU-only machines should use rules only, the gate, or cloud.

**License note:** VoiceFlow is MIT. Prefer Apache-2.0 weights (Qwen3.5, Gemma 4, S1-mini with
attribution) over AGPL ones (OpenWhispr Text Edit) as bundled defaults.

**Cloud options**, assuming 600 input tokens (prompt plus dictionary plus transcript) and 100
output tokens per dictation:
| Provider / model | $ per 1M in / out | Speed | $ per 1k dictations |
|---|---|---|---|
| Groq `openai/gpt-oss-20b` | 0.17 / 0.36 [G1] | 1,000 t/s [G1] | ~0.14 (plus reasoning tokens; set low reasoning) |
| Groq `openai/gpt-oss-120b` | 0.33 / 0.71 [G1] | 500 t/s | ~0.27 |
| Groq `qwen/qwen3.8-27b` (preview) | 0.80 / 4.00 [G1] | 450 t/s | ~0.88 |
| Cerebras `gpt-oss-120b`, `qwen-3.8-27b` | page did not render [G2] | ~3,000 / ~1,850 t/s [G2] | ? |
| Anthropic `claude-haiku-5-5` | 0.10 / 0.50 [AN] | not measured | ~0.11 |
| Anthropic `claude-haiku-4-5` | 1.00 / 5.00 [AN] | not measured | ~1.10 |
| OpenAI GPT-6 Luna | 0.10 / 0.50 (3rd-party) [OA] | ? | ~0.11 |
| Gemini 3.5 Flash-Lite / 2.5 Flash-Lite | 0.30 / 2.50 ; 0.10 / 0.40 (3rd-party) [GE] | ? | ~0.43 / ~0.10 |
| OpenRouter | pass-through prices | depends on provider | - |

A heavy user (100 dictations a day) pays about $0.33 a month on Haiku 5.5. Cost is not the
constraint; latency is.

Haiku 5.5 runs adaptive thinking by default with effort `medium`. For cleanup, set effort
`low` and disable thinking, which is allowed at effort `high` or below [AN]. The Claude price
table in the skill is cached as of 2026-11-03. OpenWhispr's registry already lists
`claude-sonnet-5-6` and `claude-opus-5-6` [O3]. Fetch model lists live; do not hard-code them.

**Meeting summaries** (≈12k input tokens per hour of meeting, 800 output tokens):
| Option | Cost per meeting-hour | Notes |
|---|---|---|
| `claude-sonnet-5-5` ($2 / $10) [AN] | ~$0.03 | Quality default |
| `claude-haiku-5-5` | ~$0.002 | Cheap default |
| Groq gpt-oss-120b | ~$0.005 | Fast |
| Local Qwen3.5-4B or Gemma 4 E4B | free | ~20-60 s on an iGPU (from the 529 pp and 24.8 tg rates above). Asynchronous, so acceptable |

Reuse one provider config across cleanup and meetings. VoiceFlow 1.6 already has
`meetings.get_llm_config` and `test_llm_connection`. Extend the test to run 5 sample cleanups
and show p50/p95 latency.

## 5. Differentiators that beat Handy

| Area | Handy today | v2 move |
|---|---|---|
| Learns with use | none | The loop in section 3, with a visible edit-rate trend |
| Cleanup | BYOK, off by default, one prompt | Rules on by default. One-click local model where hardware allows. Per-app profiles. Gated LLM |
| Per-app | shell hook | Profiles by app id: style, prompt, LLM on/off, paste method, vocabulary scope (Wispr has 4 categories, Hex has per-app steps) |
| Voice edit | none | v2.x Command Mode: selected text plus an instruction, through the same LLM config. "Scratch that" and "new line" as v2.0 rules |
| Meetings | none (requested) | Keep VoiceFlow Meeting Mode, which ADR 0003 isolates |
| Streaming overlay | has Live | Parity, plus a final re-decode with vocabulary (3c) |
| Privacy | local, no telemetry | Same, plus on-device learning, observation opt-in, and a "nothing left this machine" badge per dictation (Wispr sends text and screenshots) |
| Install | 14-33 MB | VoiceFlow 1.6.2 is 146-925 MB, which must shrink. Download models on demand |
| Platform polish | macOS permission and Wayland issues lead its tracker | Invest in onboarding, permission health checks and a Linux paste fallback chain |

## 6. Ranked list: v2.0.0 must-haves vs v2.x

**v2.0.0 (ranked):**
1. Reliable push-to-talk core on Windows, macOS and Linux (Wayland included): paste
   fallbacks, clipboard restore, permission health check. A small installer.
2. Modern local STT (Parakeet/Nemotron plus a Whisper long tail) with **vocabulary biasing**.
3. Deterministic cleanup: fillers, spoken punctuation, numbers, "scratch that", replacement
   rules, snippets.
4. Explicit learning loop: edit in history, the fix-last hotkey, add from overlay,
   candidate/active promotion, an Auto-learned tab with undo.
5. Local metrics (edit rate, zero-edit rate, repeat errors) and a "getting better" card.
6. Optional LLM cleanup: BYOK cloud (OpenAI-compatible, Anthropic, Groq, Cerebras,
   OpenRouter, Ollama) plus a bundled local model offered when a GPU or Metal is detected.
   Gate, validator and post-LLM rule pass included.
7. Per-app profiles (style category, LLM on/off, prompt, paste method).
8. Live partial text in the overlay (parity).
9. Meeting Mode carried over (summaries through the same provider config).
10. Paste-last / re-paste hotkey.

**v2.x:** passive AX/UIA/AT-SPI observation (opt-in; macOS and Windows, then Linux); Command Mode (voice edit of the selection); screen and app-text context; a dictionary-aware fine-tuned cleanup model or LoRA from the user's own corrections; offline replay eval UI; team dictionaries; language-per-hotkey (Handy #2094); whisper/low-volume mode; mobile.

## 7. Recommended default LLM setup

**Local default**
- **Always on:** deterministic rules, 0 network and under 5 ms.
- **Local cleanup:** offer it on first run when Metal/CUDA/Vulkan is present.
  - English: S1-mini Q4_K_M, 462 MB.
  - Other languages: Qwen3.5-2B-Instruct Q4_K_M, about 1.3 GB, Apache-2.0.
  - Run on llama.cpp with n-gram speculative decoding and KV prefix warming.
  - Target p95 of 300 ms or less on Apple Silicon or a discrete GPU. Vendor data for similar
    0.8-2B fine-tunes is 50-200 ms [O2].
- **CPU-only machines:** keep the LLM off by default, or run it only on gated cases with a
  "slower" label. Expect 1-3 s, from the arithmetic in section 4.

**Cloud default (BYOK; nothing leaves the machine without a key)**
- **Speed pick:** Groq `openai/gpt-oss-20b` with reasoning set low. 1,000 t/s, about $0.14 per
  1k dictations.
- **Quality pick:** `claude-haiku-5-5` with effort `low` and thinking disabled. About $0.11
  per 1k.
- **Before shipping:** measure p50/p95 latency for both with the in-app probe. No first-hand
  latency numbers were available for this report.

**Meetings:** `claude-sonnet-5-5` (about $0.03 per hour) or the local Qwen3.5-4B, both
asynchronous.

## Sources

- [H0] gh api repos/cjpais/Handy, read 2026-12-24. | [H1] https://github.com/cjpais/Handy/releases (v0.9.8 2026-10-03 to v0.10.3 2026-12-07), read 2026-12-24. | [H2] https://github.com/cjpais/Handy/blob/main/README.md, read 2026-12-24. | [H3] https://github.com/cjpais/Handy/blob/main/src-tauri/src/settings.rs, read 2026-12-24. | [H4] https://github.com/cjpais/Handy/blob/main/src-tauri/src/catalog/catalog.json, read 2026-12-24. | [H5] gh search: repo:cjpais/Handy is:issue is:open sort:reactions, 2026-12-24. | [H6] GraphQL scan of all 691 cjpais/Handy Discussions ranked by upvotes, 2026-12-24. | [H7] gh release view v0.10.3 (asset sizes and download counts), 2026-12-24; VoiceFlow v1.6.2 assets, 2026-12-24. | [H8] https://github.com/cjpais/Handy/pull/1597 (merged 2026-07-07). | [H9] https://github.com/cjpais/Handy/blob/main/src-tauri/src/audio_toolkit/text.rs, read 2026-12-24.
- [T1] https://github.com/handy-computer/transcribe.cpp (MIT), read 2026-12-24. | [T2] https://github.com/handy-computer/transcribe.cpp/blob/main/docs/prompting.md, read 2026-12-24.
- [W1] https://wisprflow.ai/pricing, read 2026-12-24. | [W2] https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary ("updated 5 days ago"), read 2026-12-24. | [W3] https://wisprflow.ai/canto-1-results (2026-09-11). | [W4] https://releasebot.io/updates/wispr-flow (Canto-2, 2026-11-24; Linux, 2026-12-16), read 2026-12-24. | [W5] https://wisprflow.ai/post/flow-on-linux (2026-12-16). | [W6] https://wisprflow.ai/post/technical-challenges (2025-09-11). | [W7] https://www.baseten.co/resources/customers/wispr-flow/ (undated, read 2026-12-24). | [W8] https://wisprflow.ai/post/personalized-style (2025-10-29). | [W9] https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode ; https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness (search excerpts, 2026-12-24). | [W10] https://releasebot.io/updates/wispr-flow (Dec 2026 notes).
- [W2b] https://docs.wisprflow.ai/get-started/dictionary and https://wispr.notion.site/Dictionary-1992ebdc733481a08064efd983f19f0f (auto-learn; search snippets only), 2026-12-24.
- [S1] https://superwhisper.com/docs/billing/plans.md, read 2026-12-24. | [S2] https://huggingface.co/superwhisper/s1-mini (created 2026-08-12) ; https://superwhisper.com/blog/s1.
- [A1] https://aquavoice.com/pricing, read 2026-12-24. | [A2] https://aquavoice.com/blog/building-voice-model-for-code (vendor benchmark).
- [V1] https://github.com/Beingpax/VoiceInk README (GPL-3.0, 7.5k stars), 2026-12-24.
- [M1] https://usevoicy.com/blog/macwhisper-pricing/ and https://www.getvoibe.com/resources/macwhisper-pricing/ (3rd-party, 2026).
- [O1] https://github.com/OpenWhispr/openwhispr README and model-registry (MIT, 14.1k stars, v2.31 2026-12-23). | [O2] https://huggingface.co/OpenWhispr/openwhispr-text-edit-0.8b-GGUF (created 2026-12-07, AGPL-3.0). | [O3] https://github.com/OpenWhispr/openwhispr/blob/main/model-registry/registry/cloud-providers.json, 2026-12-24.
- [F1] https://github.com/altic-dev/FluidVoice README (GPL-3.0, 13.8k stars), 2026-12-24.
- [X1] https://github.com/anomalyco/hex README (MIT, 11.7k stars, created 2026-07-17). | [X2] gh api for Kieirra/murmure, voquill/voquill, zachlatta/freeflow, 2026-12-24 ; https://www.datacamp.com/blog/wispr-flow-alternatives.
- [MO1] https://apps.apple.com/app/id6755956193 (App Store listing, read 2026-12-24).
- [WI1] https://willowvoice.com/pricing ; https://www.getvoibe.com/resources/willow-voice-pricing/ (3rd-party, 2026).
- [P1] https://electronjs.org/docs/latest/tutorial/accessibility ; https://lists.apple.com/archives/accessibility-dev/2020/Sep/msg00007.html. | [P2] https://developer.chrome.com/blog/windows-uia-support-update. | [P3] https://learn.microsoft.com/en-us/windows/win32/WinAuto/uiauto-about-text-and-textrange-patterns. | [P4] https://sources.debian.org/src/at-spi2-core/2.59.1-1/xml/Text.xml ; https://blog.gtk.org/2024/03/08/accessibility-improvements-in-gtk-4-14/.
- [C1] https://github.com/SYSTRAN/faster-whisper/blob/master/faster_whisper/transcribe.py (get_prompt, lines ~1567-1595), read 2026-12-24. | [C2] https://k2-fsa.github.io/sherpa/onnx/hotwords/index.html ; https://docs.nvidia.com/nemo-framework/user-guide/26.02/nemotoolkit/asr/asr_customization/word_boosting.html.
- [L1] https://huggingface.co/Qwen/Qwen3.5-0.8B ; https://artificialanalysis.ai/articles/qwen3-5-small-models (2026-03-05). | [L2] https://ewams.net/?date=2026%2F04%2F26&view=How_to_Benchmark_AI_Performance_with_llama-bench_%28llama.cpp%29 (2026-04-26). | [L3] https://llamaperf.com/model/qwen3-5 (community reports to 2026-12-14). | [L4] https://www.liquid.ai/blog/introducing-lfm2-5-the-next-generation-of-on-device-ai (vendor). | [L5] https://www.ghacks.net/2026/04/06/google-releases-gemma-4-in-four-model-sizes-under-apache-2-0-license/.
- [G1] https://console.groq.com/docs/models, read 2026-12-24. | [G2] https://inference-docs.cerebras.ai/models/overview, read 2026-12-24 (pricing page redirected and did not render).
- [AN] claude-api skill model table (cached 2026-11-03), read 2026-12-24.
- [OA] https://www.morphllm.com/openai-api-pricing (3rd-party, Dec 2026).
- [GE] https://www.getmaxim.ai/bifrost/llm-cost-calculator/model/gemini-flash-lite (2026-12-21) ; https://pricepertoken.com/pricing-page/model/google-gemini-2.5-flash-lite.

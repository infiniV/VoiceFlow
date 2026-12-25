import type { Take } from "@/dashboard/takes";
import type {
  CapabilityReport_Serialize,
  DeviceInfo,
  DictationRecord_Serialize,
  DictionaryEntry_Serialize,
  LearningMetrics,
  MeetingSegment,
  ModelRow_Serialize,
  Paths,
  ProviderRow_Serialize,
  Recording_Serialize,
  Settings_Serialize,
  Stats_Serialize,
  Suggestion,
  UpdateState,
  Updates_Serialize,
} from "@/lib/bindings";

const MIN = 60_000;
const at = (minutesAgo: number) => new Date(Date.UTC(2026, 11, 24, 10, 0) - minutesAgo * MIN).toISOString();

export function settingsFixture(): Settings_Serialize {
  return {
    version: 2,
    general: { onboarding_done: true, launch_at_login: false, learning: true, offline: false, updates: true },
    hotkeys: {
      hold: ["Ctrl", "Super"],
      toggle: ["Ctrl", "Alt", { Char: "d" }],
      fix_last: ["Ctrl", "Alt", { Char: "f" }],
      paste_last: null,
      language_hold: null,
      method: "Auto",
    },
    audio: { input: null, cues: true },
    stt: { model: "cohere-2-nano-q8", language: "Auto", compute: "Auto", alt_language: { Code: "en" }, unload_after: "Min15" },
    text: {
      fillers: true,
      spoken_punctuation: false,
      scratch_that: false,
      file_names: true,
      cleanup: {
        enabled: false,
        provider: null,
        model: "",
        style: "Natural",
        instruction: "",
      },
    },
    output: { mode: "Paste", chord: "Auto", restore_clipboard: true, prepend_space: false, append_space: false, per_app: [] },
    ui: { theme: "System", overlay: true, overlay_position: "Bottom", live_words: true, reduced_motion: false },
    history: { retention: "Days90", keep_audio: true },
    meetings: {
      mic: null,
      loopback: null,
      auto_transcribe: true,
      auto_summarize: false,
      auto_title: true,
      summary_provider: null,
      summary_model: "",
      summary_prompt: null,
    },
  };
}

const delivery = { Pasted: { method: "VirtualKeyboard" as const } };

export function record(
  id: number,
  minutesAgo: number,
  pasted: string,
  extra: Partial<Take> = {},
): Take {
  return {
    id,
    created_at: at(minutesAgo),
    app: "firefox",
    raw: pasted,
    after_rules: pasted,
    after_llm: null,
    pasted,
    pauses: [],
    sent_to: "Nobody",
    fin: null,
    edit_rate: null,
    audio_ms: 4200,
    stt_model: "parakeet-tdt-0.6b-v3",
    llm_model: null,
    t_stt_ms: 180,
    t_tail_ms: 120,
    t_rules_ms: 2,
    t_llm_ms: null,
    t_paste_ms: 38,
    delivery,
    saved: false,
    outcome: "Delivered",
    ended_at: at(minutesAgo),
    has_audio: minutesAgo < 24 * 60,
    ...extra,
  };
}

export function historyFixture(): Take[] {
  return [
    record(12, 4, "Can you deploy the cooper net ease cluster before the standup tomorrow?", { app: "slack" }),
    record(11, 22, "The quarterly numbers look good, let's ship the release notes on Friday.", { app: "thunderbird" }),
    record(10, 95, "Remind me to rename the tauri specta bindings after the merge.", {
      app: "code",
      fin: "Remind me to rename the tauri-specta bindings after the merge.",
      edit_rate: 0.08,
      saved: true,
    }),
    record(9, 60 * 26, "Draft a reply saying the meeting moved to three thirty.", {
      app: null,
      delivery: { Copied: { reason: "No focused text field" } },
    }),
    record(8, 60 * 27, "Wayland layer shell keeps the overlay above full screen apps.", { app: "obsidian" }),
  ];
}

/** A long prompt with three pauses, the way the speech worker hands it over: pieces of text and when each one starts. */
const LONG: [number, string][] = [
  [0, "The upload queue in parcel-tracker loses jobs when the laptop goes to sleep. I think the worker holds the lease in memory, so when it wakes up it believes it still owns the job, but the server has already given it to somebody else."],
  [31_000, "Before you change anything, write a test that fails. Start the worker, take one job, move the clock forward two minutes, and check that the job is picked up exactly once. Put it next to the other tests in queue_lease_test.go."],
  [64_000, "Then fix it by storing the lease expiry in the jobs table, not in the worker. Don't add a new dependency, and leave the retry logic in backoff.go alone. It's ugly, but it works and people rely on the timing."],
  [97_000, "When you're done, show me the test output and tell me what you were unsure about."],
];

function longTake(id: number, minutesAgo: number): Take {
  let word = 0;
  const pauses = LONG.map(([at_ms, text]) => {
    const p = { word, at_ms };
    word += text.split(" ").length;
    return p;
  }).slice(1);
  return record(id, minutesAgo, LONG.map(([, text]) => text).join(" "), { app: "kitty", audio_ms: 108_000, pauses });
}

const failed = (id: number, minutesAgo: number) =>
  record(id, minutesAgo, "", { app: "kitty", audio_ms: 41_000, outcome: { Failed: { error: "the speech worker stopped" } } });

/** Histories for the browser mock (`?history=long`) and the tests. */
export const histories = {
  long: () => [
    longTake(24, 1),
    record(23, 12, "Look at the failing build first. It says the migration ran twice on the staging database, which should not be possible, because we take a lock before we start. Check whether the lock is released when the first run times out. If that's it, I want the smallest fix you can find, and a note in the changelog. If it's something else, stop and tell me what you found before you touch any code.", { app: "kitty", audio_ms: 47_000 }),
    record(22, 46, "", { app: "foot", audio_ms: 9_000, outcome: { Empty: { why: "DeadMic" } } }),
    record(21, 47, "Rename pendingUploads to queuedUploads everywhere, including the tests, and run them.", { app: "foot", audio_ms: 9_000 }),
    record(20, 90, "Can we move the review to Thursday? I'd rather show you something that works.", { app: "slack", audio_ms: 8_000 }),
    ...historyFixture().slice(3),
  ],
  failed: () => [failed(31, 1), ...historyFixture()],
  empty: () => [] as Take[],
};

/**
 * Stats and learning metrics are computed from the mock history, so the
 * dashboard never shows a number the visible rows do not back up.
 */
export function statsFixture(history: DictationRecord_Serialize[]): Stats_Serialize {
  const wordsOf = (h: DictationRecord_Serialize) => (h.fin ?? h.pasted).split(/\s+/).filter(Boolean).length;
  const today = new Date().toDateString();
  const latencies = history.map((h) => h.t_tail_ms + h.t_rules_ms + (h.t_llm_ms ?? 0) + h.t_paste_ms).sort((a, b) => a - b);
  return {
    dictations: history.length,
    words: history.reduce((n, h) => n + wordsOf(h), 0),
    audio_ms: history.reduce((n, h) => n + h.audio_ms, 0),
    words_today: history.filter((h) => new Date(h.created_at).toDateString() === today).reduce((n, h) => n + wordsOf(h), 0),
    release_to_paste_p50_ms: latencies.length ? latencies[Math.floor(latencies.length / 2)] : null,
  };
}

export function metricsFixture(history: DictationRecord_Serialize[]): LearningMetrics {
  const words = history.reduce((n, h) => n + h.pasted.split(/\s+/).filter(Boolean).length, 0);
  const edits = history.reduce((n, h) => n + (h.edit_rate ?? 0) * h.pasted.split(/\s+/).filter(Boolean).length, 0);
  return {
    edits_per_100_words: words ? Math.round((edits / words) * 1000) / 10 : null,
    zero_edit_rate: history.length ? history.filter((h) => h.fin == null).length / history.length : null,
    repeat_error_rate: 0,
    active_rules: 0,
    candidates: 0,
    window: history.length,
  };
}

function entry(id: number, term: string, heard_as: string[], extra: Partial<DictionaryEntry_Serialize> = {}): DictionaryEntry_Serialize {
  return {
    id,
    term,
    heard_as,
    kind: "Replacement",
    expansion: null,
    apps: [],
    source: "Manual",
    status: "Active",
    stt_bias: true,
    case_sensitive: false,
    hits: 0,
    misses: 0,
    created_at: at(60 * 24 * 5),
    last_used_at: null,
    ...extra,
  };
}

export function dictionaryFixture(): DictionaryEntry_Serialize[] {
  return [
    entry(1, "Tauri", ["tory", "tarry"], { hits: 41, last_used_at: at(30) }),
    entry(2, "PipeWire", ["pipe wire"], { hits: 12 }),
    entry(3, "VoiceFlow", [], { kind: "Vocab", hits: 88 }),
    entry(4, "Hyprland", ["hyper land"], { source: "HistoryEdit", hits: 3, created_at: at(60 * 3) }),
    entry(5, "tauri-specta", ["tauri specta"], { source: "HistoryEdit", status: "Candidate", hits: 1, created_at: at(95) }),
    entry(6, "Parakeet", ["para keet"], { source: "FixLast", status: "Candidate", hits: 1 }),
    entry(7, "sig", [], { kind: "Snippet", expansion: "Best,\n[Your name]", stt_bias: false }),
    entry(8, "gonna", ["going to"], { status: "Rejected", source: "HistoryEdit" }),
  ];
}

export function suggestionsFixture(): Suggestion[] {
  return [
    { id: 52, entry: 6, heard: "para keet", term: "Parakeet" },
    { id: 51, entry: 5, heard: "tauri specta", term: "tauri-specta" },
  ];
}

export function devicesFixture(): DeviceInfo[] {
  return [
    { key: "alsa:pipewire", name: "PipeWire Sound Server", kind: "Mic", is_default: true },
    { key: "alsa:usb-yeti", name: "Blue Yeti USB Microphone", kind: "Mic", is_default: false },
    { key: "pulse:monitor.speakers", name: "Speakers (monitor)", kind: "Loopback", is_default: true },
  ];
}

const spec = (
  id: string,
  name: string,
  family: ModelRow_Serialize["spec"]["family"],
  bytesSize: number,
  role: ModelRow_Serialize["spec"]["role"],
  languages: string[],
  extra: Partial<ModelRow_Serialize["spec"]> = {},
): ModelRow_Serialize["spec"] => ({
  id,
  name,
  family,
  file: `${id}.gguf`,
  url: `https://huggingface.co/voiceflow/${id}/resolve/main/${id}.gguf`,
  mirror: null,
  bytes: bytesSize,
  sha256: "0".repeat(64),
  languages,
  vocabulary: false,
  word_timestamps: true,
  role,
  gpu_recommended: false,
  ...extra,
});

const COHERE = ["en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar"];
const PARAKEET = ["bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt", "pl", "pt", "ro", "ru", "sk", "sl", "es", "sv", "uk"];
const QWEN = ["zh", "en", "yue", "ar", "de", "fr", "es", "pt", "id", "it", "ko", "ru", "th", "vi", "ja", "tr", "hi", "ms", "nl", "sv", "da", "fi", "pl", "cs", "fil", "fa", "el", "ro", "hu", "mk"];
const WHISPER = [...PARAKEET, ...COHERE, "cy", "gl", "hi", "id", "is", "ka", "sw", "ta", "th", "tr", "ur"];

/** Names, sizes and roles from crates/vf-stt/catalog.json. The states are made up. */
export function modelsFixture(): ModelRow_Serialize[] {
  const missing = { status: "Missing" as const, selected: false };
  return [
    { spec: spec("cohere-2-nano-q8", "Cohere Transcribe 2 Nano", "CohereTranscribe", 527_797_280, "Default", COHERE), status: "Ready", selected: true },
    { spec: spec("cohere-2-nano-q4", "Cohere Transcribe 2 Nano (small)", "CohereTranscribe", 334_728_224, "LowRam", COHERE), ...missing },
    { spec: spec("parakeet-v3-q8", "Parakeet TDT 0.6B v3", "Parakeet", 739_508_576, "Dictionary", PARAKEET, { vocabulary: true }), status: "Ready", selected: false },
    { spec: spec("parakeet-110m-q8", "Parakeet TDT-CTC 110M", "Parakeet", 135_373_280, "LowEnd", ["en"], { vocabulary: true }), ...missing },
    { spec: spec("cohere-2-q4", "Cohere Transcribe 2", "CohereTranscribe", 1_404_711_296, "Accurate", COHERE, { gpu_recommended: true }), status: { Downloading: { done: 604_000_000, total: 1_404_711_296, bps: 18_400_000 } }, selected: false },
    { spec: spec("whisper-turbo-q4", "Whisper large-v3-turbo", "Whisper", 536_069_696, "Multilingual", [...new Set(WHISPER)]), ...missing },
    { spec: spec("qwen3-asr-0.6b-q8", "Qwen3-ASR 0.6B", "Qwen3Asr", 850_423_456, "Multilingual", QWEN, { vocabulary: true }), status: { Failed: { error: "the file did not match its checksum" } }, selected: false },
    { spec: spec("gigaam-v4-q8", "GigaAM v4 (Russian)", "GigaAm", 255_076_352, "Multilingual", ["ru", "en"]), ...missing },
  ];
}

/** The presets of vf-llm. Ollama and OpenAI name no default model there, so the page has to find one. */
export function providersFixture(): ProviderRow_Serialize[] {
  return [
    { provider: { id: "ollama", kind: "OpenAiCompatible", name: "Ollama", base_url: "http://localhost:11434/v1", default_model: null }, has_key: false, preset: true },
    { provider: { id: "openai", kind: "OpenAiCompatible", name: "OpenAI", base_url: "https://api.openai.com/v1", default_model: null }, has_key: true, preset: true },
    { provider: { id: "anthropic", kind: "Anthropic", name: "Anthropic", base_url: "https://api.anthropic.com/v1", default_model: "claude-haiku-5-5" }, has_key: false, preset: true },
  ];
}

export function recordingsFixture(): Recording_Serialize[] {
  const base = {
    channels: 2,
    sources: ["Mic", "Loopback"] as Recording_Serialize["sources"],
    state: "Finished" as const,
    summary_text: null,
    notes: null,
    imported_from_v1: false,
  };
  return [
    {
      ...base,
      id: 3,
      title: "Weekly sync: the new shop page",
      audio_path: "/home/user/.local/share/voiceflow/recordings/3.wav",
      duration_ms: 31 * MIN + 12_000,
      transcript: "Done",
      summary: "Done",
      summary_text:
        "## Decisions\n- The new shop page goes live on the thirtieth.\n- Gift cards wait until February.\n\n## Action items\n- Me: finish the checkout on small phones.\n- Them: send the last product photos.",
      created_at: at(60 * 3),
      updated_at: at(60 * 2),
    },
    {
      ...base,
      id: 2,
      title: "Design review",
      audio_path: "/home/user/.local/share/voiceflow/recordings/2.wav",
      duration_ms: 12 * MIN + 40_000,
      transcript: { Running: { progress: 0.42 } },
      summary: "Idle",
      created_at: at(60 * 28),
      updated_at: at(60 * 28),
    },
    {
      ...base,
      id: 1,
      title: null,
      audio_path: "/home/user/.VoiceFlow/recordings/meeting_2026-11-02.wav",
      duration_ms: 48 * MIN,
      channels: 1,
      sources: ["Mic"],
      transcript: "Idle",
      summary: "Idle",
      imported_from_v1: true,
      created_at: at(60 * 24 * 50),
      updated_at: at(60 * 24 * 50),
    },
  ];
}

/** A meeting whose disk filled up on the way. */
export function cutShortFixture(): Recording_Serialize {
  return {
    ...recordingsFixture()[0],
    id: 4,
    title: "Budget call",
    audio_path: "/home/user/.local/share/voiceflow/recordings/4.wav",
    duration_ms: 12 * MIN + 30_000,
    state: "OutOfSpace",
    summary: "Idle",
    summary_text: null,
    created_at: at(20),
    updated_at: at(8),
  };
}

export function segmentsFixture(): MeetingSegment[] {
  const lines: [MeetingSegment["speaker"], string][] = [
    ["Them", "Okay, let's start with the new shop page. Where are we?"],
    ["Me", "The product pages are done. Search works too, and it finds things when you misspell them."],
    ["Them", "Nice. And the checkout?"],
    ["Me", "It works, but on a small phone the last button sits below the keyboard. I'll fix that this week."],
    ["Them", "Good. Can we still go live on the thirtieth?"],
    ["Me", "Yes, if the last product photos are here by Monday."],
  ];
  let t = 0;
  return lines.map(([speaker, text]) => {
    const start_ms = t;
    // Spread over the 31 minutes of the first recording.
    t += (4000 + text.length * 60) * 38;
    return { start_ms, end_ms: t, speaker, text };
  });
}

export function capabilitiesFixture(): CapabilityReport_Serialize {
  return {
    caps: {
      os: "Linux",
      session: { Wayland: { compositor: "Hyprland" } },
      flatpak: false,
      hotkey: ["Portal", "CompositorBind"],
      inject: ["VirtualKeyboard", "WtypeBin"],
      clipboard: ["DataControl"],
      overlay: "LayerShell",
      tray: false,
      loopback: true,
    },
    // What crates/vf-platform/src/report.rs says on Hyprland, on a computer without a tray.
    rows: [
      {
        capability: "hotkey",
        method: "Portal",
        state: "Degraded",
        why: "On Hyprland you connect the key yourself. Add these lines to your Hyprland settings file.",
        fix: {
          Snippet: {
            label: "Add to ~/.config/hypr/bindings.lua",
            text: "hl.bind(\"SUPER + Control_L\", hl.dsp.global(\"io.github.infiniv.VoiceFlow:hold\"), { description = \"VoiceFlow: dictate (tap or hold)\" })\nhl.bind(\"CTRL + Super_L\", hl.dsp.global(\"io.github.infiniv.VoiceFlow:hold\"), { description = \"VoiceFlow: dictate (tap or hold)\" })\nhl.bind(\"Control_L\", hl.dsp.global(\"io.github.infiniv.VoiceFlow:hold\"), { release = true, ignore_mods = true, non_consuming = true, transparent = true, description = \"VoiceFlow: dictation key up\" })\nhl.bind(\"Super_L\", hl.dsp.global(\"io.github.infiniv.VoiceFlow:hold\"), { release = true, ignore_mods = true, non_consuming = true, transparent = true, description = \"VoiceFlow: dictation key up\" })\n",
          },
        },
      },
      { capability: "paste", method: "VirtualKeyboard", state: "Ok", why: "Works.", fix: null },
      { capability: "clipboard", method: "DataControl", state: "Ok", why: "Works.", fix: null },
      { capability: "overlay", method: "LayerShell", state: "Ok", why: "Works. It never takes clicks or typing from other apps.", fix: null },
      {
        capability: "tray",
        method: null,
        state: "Missing",
        why: "This desktop has no tray, so there is no VoiceFlow icon.",
        fix: { Snippet: { label: "Use a bar with a tray. In waybar, add this", text: '"modules-right": ["tray"]' } },
      },
      { capability: "loopback", method: null, state: "Ok", why: "Works. Meetings can record what the computer plays.", fix: null },
    ],
  };
}

/** Desktops for setup: `ready` needs nothing, `copy` cannot paste, `asks` wants to be asked before it lets us paste, `lines` wants a change for the key, `otherkey` cannot be asked for the key. */
export function desktopFixture(name: "ready" | "copy" | "asks" | "lines" | "otherkey"): CapabilityReport_Serialize {
  const report = capabilitiesFixture();
  if (name === "lines") return report;
  const cannotPaste = {
    capability: "paste",
    method: null,
    state: "Missing" as const,
    why: "VoiceFlow can't press the paste keys here, so it copies the text and you paste it.",
    fix: { Command: { label: "Install VoiceFlow's deb or rpm, or run this and start VoiceFlow again. Every app you run can then press keys", cmd: "sudo udevadm control --reload", needs_root: true } },
  };
  const cannotAsk = { capability: "hotkey", method: "Portal", state: "Degraded" as const, why: "VoiceFlow can't ask GNOME for Ctrl+Super. Pick a key like F9 instead.", fix: null };
  const asks = {
    capability: "paste",
    method: "RemoteDesktop",
    state: "Missing" as const,
    why: "GNOME has to agree once before VoiceFlow can paste. Until then it copies the text and you paste it.",
    fix: { Allow: { label: "Allow pasting" } },
  };
  const rows = report.rows.map((r) => {
    if (name === "asks" && r.capability === "paste") return asks;
    if (name === "copy" && r.capability === "paste") return cannotPaste;
    if (name === "otherkey" && r.capability === "hotkey") return cannotAsk;
    return { ...r, state: "Ok" as const, why: "Works.", fix: null };
  });
  return { ...report, rows };
}

/** A short one, in the form of `render` in report.rs. */
export function reportFixture(): string {
  return [
    "VoiceFlow problem report",
    "Nothing you said is in it. VoiceFlow has not sent it to anyone.",
    "",
    "Version: 2.0.0 (test, built from source)",
    "Desktop: Hyprland on Wayland",
    "Updates: stable, last looked 2026-12-24 09:00 UTC",
    "Speech model: cohere-2-nano-q8",
    "",
    "Last crash",
    "  none",
    "",
    "The last 1 dictations, newest first (times in ms)",
    "  audio 4200, speech 180, wait 120, rules 2, rewrite no, paste 38: delivered, pasted by VirtualKeyboard, cohere-2-nano-q8",
  ].join("\n");
}

export function pathsFixture(): Paths {
  const root = "/home/user/.local/share/voiceflow";
  return {
    data_dir: root,
    db: `${root}/voiceflow.db`,
    models: `${root}/models`,
    recordings: `${root}/recordings`,
    audio: `${root}/audio`,
    takes: `${root}/takes`,
    exports: `${root}/exports`,
    logs: `${root}/logs`,
  };
}

export function updatesFixture(state: UpdateState = "Idle"): Updates_Serialize {
  return { state, version: "2.0.0", last_check: Math.floor(Date.now() / 1000) - 3600 };
}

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
} from "@/lib/bindings";

const MIN = 60_000;
const at = (minutesAgo: number) => new Date(Date.UTC(2026, 11, 24, 10, 0) - minutesAgo * MIN).toISOString();

export function settingsFixture(): Settings_Serialize {
  return {
    version: 2,
    general: { onboarding_done: true, launch_at_login: false, learning: true },
    hotkeys: {
      hold: ["Ctrl", "Super"],
      toggle: ["Ctrl", "Alt", { Char: "d" }],
      fix_last: ["Ctrl", "Alt", { Char: "f" }],
      paste_last: null,
      language_hold: null,
      method: "Auto",
    },
    audio: { input: null, cues: true },
    stt: { model: "parakeet-tdt-0.6b-v3", language: "Auto", compute: "Auto", alt_language: { Code: "en" }, unload_after: "Min15" },
    text: {
      fillers: true,
      spoken_punctuation: false,
      scratch_that: false,
      cleanup: {
        enabled: false,
        provider: null,
        model: "",
        style: "Natural",
        instruction: "",
      },
    },
    output: { mode: "Paste", chord: "Auto", restore_clipboard: true, prepend_space: false, append_space: false, per_app: [] },
    ui: { theme: "System", overlay: true, overlay_position: "Bottom", reduced_motion: false },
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
  return record(id, minutesAgo, LONG.map(([, text]) => text).join(" "), { app: "Claude Code", audio_ms: 108_000, pauses });
}

const failed = (id: number, minutesAgo: number) =>
  record(id, minutesAgo, "", { app: "Claude Code", audio_ms: 41_000, outcome: { Failed: { error: "the speech worker stopped" } } });

/** Histories for the browser mock (`?history=long`) and the tests. */
export const histories = {
  long: () => [
    longTake(24, 1),
    record(23, 12, "Look at the failing build first. It says the migration ran twice on the staging database, which should not be possible, because we take a lock before we start. Check whether the lock is released when the first run times out. If that's it, I want the smallest fix you can find, and a note in the changelog. If it's something else, stop and tell me what you found before you touch any code.", { app: "Claude Code", audio_ms: 47_000 }),
    record(22, 46, "", { app: "Codex", audio_ms: 9_000, outcome: { Empty: { why: "DeadMic" } } }),
    record(21, 47, "Rename pendingUploads to queuedUploads everywhere, including the tests, and run them.", { app: "Codex", audio_ms: 9_000 }),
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
  vocabulary: family !== "Parakeet",
  word_timestamps: true,
  role,
  gpu_recommended: false,
  ...extra,
});

export function modelsFixture(): ModelRow_Serialize[] {
  return [
    { spec: spec("parakeet-tdt-0.6b-v3", "Parakeet TDT 0.6B v3", "Parakeet", 640_000_000, "Default", ["en", "de", "fr", "es", "+21"]), status: "Ready", selected: true },
    { spec: spec("whisper-base-en", "Whisper Base (English)", "Whisper", 148_000_000, "LowRam", ["en"]), status: "Missing", selected: false },
    { spec: spec("whisper-large-v3-turbo", "Whisper Large v3 Turbo", "Whisper", 1_620_000_000, "Multilingual", ["99 languages"], { gpu_recommended: true }), status: { Downloading: { done: 712_000_000, total: 1_620_000_000, bps: 18_400_000 } }, selected: false },
    { spec: spec("cohere-transcribe-2b", "Cohere Transcribe 2B", "CohereTranscribe", 2_100_000_000, "Accurate", ["en", "+13"], { gpu_recommended: true }), status: "Missing", selected: false },
    { spec: spec("qwen3-asr-0.6b-q8", "Qwen3-ASR 0.6B", "Qwen3Asr", 850_000_000, "Multilingual", ["zh", "en", "+28"]), status: "Missing", selected: false },
    { spec: spec("whisper-small", "Whisper Small", "Whisper", 488_000_000, "Dictionary", ["99 languages"]), status: { Failed: { error: "checksum mismatch" } }, selected: false },
    { spec: spec("silero-vad-5", "Silero VAD 5", "Vad", 2_300_000, "Aux", []), status: "Ready", selected: false },
  ];
}

export function providersFixture(): ProviderRow_Serialize[] {
  return [
    { provider: { id: "ollama", kind: "OpenAiCompatible", name: "Ollama (local)", base_url: "http://127.0.0.1:11434/v1", default_model: "qwen3:4b" }, has_key: false, preset: true },
    { provider: { id: "openai", kind: "OpenAiCompatible", name: "OpenAI", base_url: "https://api.openai.com/v1", default_model: "gpt-5-mini" }, has_key: true, preset: true },
    { provider: { id: "anthropic", kind: "Anthropic", name: "Anthropic", base_url: "https://api.anthropic.com", default_model: null }, has_key: false, preset: true },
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
      title: "Weekly sync: release train",
      audio_path: "/home/user/.local/share/voiceflow/recordings/3.wav",
      duration_ms: 31 * MIN + 12_000,
      transcript: "Done",
      summary: "Done",
      summary_text:
        "## Decisions\n- Ship v2.0.0 on the 30th, Linux first.\n- Keep Meeting Mode in scope.\n\n## Action items\n- Me: finish the overlay polish.\n- Them: draft the release notes.",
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
    ["Them", "Okay, let's start with the release train. Where are we on the Linux build?"],
    ["Me", "The AppImage is green. The overlay uses layer shell on Hyprland and Sway now."],
    ["Them", "Nice. And GNOME?"],
    ["Me", "GNOME falls back to a normal always-on-top window. It works, it just isn't click-through yet."],
    ["Them", "Fine for 2.0. Can we still ship on the thirtieth?"],
    ["Me", "Yes, if release notes land by Monday."],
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
      tray: true,
      loopback: true,
    },
    rows: [
      {
        capability: "hotkey",
        method: "Portal",
        state: "Degraded",
        why: "Hyprland lets the user, not the app, bind the key: add these lines to the Hyprland config",
        fix: {
          Snippet: {
            label: "Add to ~/.config/hypr/bindings.lua",
            text: 'hl.bind("CTRL + SUPER + Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { description = "VoiceFlow: hold to dictate" })\nhl.bind("CTRL + SUPER + Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { release = true, description = "VoiceFlow: release" })',
          },
        },
      },
      { capability: "Paste", method: "VirtualKeyboard", state: "Ok", why: "Hyprland supports zwp_virtual_keyboard_v1.", fix: null },
      { capability: "Clipboard", method: "DataControl", state: "Ok", why: "wlr-data-control is available.", fix: null },
      {
        capability: "Overlay",
        method: "LayerShell",
        state: "Degraded",
        why: "Layer shell works, but click-through needs a window rule on Hyprland.",
        fix: { Snippet: { label: "Add to hyprland.conf", text: "windowrule = nofocus, class:^(voiceflow-overlay)$\nwindowrule = pin, class:^(voiceflow-overlay)$" } },
      },
      {
        capability: "Uinput fallback",
        method: null,
        state: "Missing",
        why: "/dev/uinput is not writable, so the last-resort typing path is off.",
        fix: { Command: { label: "Grant uinput access", cmd: "sudo usermod -aG input $USER && echo 'KERNEL==\"uinput\", GROUP=\"input\", MODE=\"0660\"' | sudo tee /etc/udev/rules.d/80-uinput.rules", needs_root: true } },
      },
      { capability: "System audio", method: "PipeWire", state: "Ok", why: "Monitor sources found for Meeting Mode.", fix: null },
      {
        capability: "Cleanup",
        method: null,
        state: "Missing",
        why: "No LLM provider has a key yet, so AI cleanup is off.",
        fix: { OpenSettings: { label: "Add a provider", pane: "providers" } },
      },
      {
        capability: "Autostart",
        method: null,
        state: "Degraded",
        why: "The XDG autostart entry is missing.",
        fix: { Link: { label: "How autostart works", url: "https://github.com/infiniV/VoiceFlow/wiki/Autostart" } },
      },
    ],
  };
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

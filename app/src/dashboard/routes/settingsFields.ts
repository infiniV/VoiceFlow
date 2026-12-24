import type { HotkeyMethod } from "@/lib/bindings";

export type FieldKind =
  | { type: "bool" }
  | { type: "enum"; options: { value: string; label: string }[] }
  | { type: "text"; placeholder?: string; nullable?: boolean; multiline?: boolean }
  | { type: "chord" }
  | { type: "method"; options: HotkeyMethod[] }
  | { type: "device"; kind: "Mic" | "Loopback" }
  | { type: "model" }
  | { type: "language" }
  | { type: "provider" }
  | { type: "perApp" }
  | { type: "prompts" }
  | { type: "promptSelect" };

export type SectionId = "general" | "hotkeys" | "audio" | "stt" | "text" | "cleanup" | "output" | "ui" | "history" | "meetings";

export type Field = { path: string; section: SectionId; label: string; help?: string; kind: FieldKind };

const opts = (...pairs: [string, string][]) => pairs.map(([value, label]) => ({ value, label }));
const bool: FieldKind = { type: "bool" };
const styles = opts(["Natural", "Natural"], ["Formal", "Formal"], ["Casual", "Casual"], ["Code", "Code"]);

export const sections: { id: SectionId; title: string; lead: string }[] = [
  { id: "general", title: "General", lead: "Startup and learning." },
  { id: "hotkeys", title: "Hotkeys", lead: "Click a shortcut, then press the keys. Modifier-only combos work." },
  { id: "audio", title: "Audio", lead: "Which microphone to listen to." },
  { id: "stt", title: "Speech to text", lead: "The local model that turns speech into text." },
  { id: "text", title: "Text rules", lead: "Fast, deterministic fixes applied to every dictation." },
  { id: "cleanup", title: "AI cleanup", lead: "Optional LLM pass. Off by default; learned spellings still win." },
  { id: "output", title: "Output", lead: "How text reaches the focused app." },
  { id: "ui", title: "Interface", lead: "Theme and the floating pill." },
  { id: "history", title: "History", lead: "What VoiceFlow keeps on disk." },
  { id: "meetings", title: "Meetings", lead: "Sources and what happens after a recording stops." },
];

export const fields: Field[] = [
  { path: "general.launch_at_login", section: "general", label: "Launch at login", kind: bool },
  { path: "general.learning", section: "general", label: "Learn from corrections", help: "Edits in history and the fix-last hotkey teach the dictionary.", kind: bool },
  { path: "general.onboarding_done", section: "general", label: "Onboarding finished", help: "Turn off to see the setup guide on next open.", kind: bool },

  { path: "hotkeys.hold", section: "hotkeys", label: "Hold to talk", help: "Hold, speak, release.", kind: { type: "chord" } },
  { path: "hotkeys.toggle", section: "hotkeys", label: "Toggle recording", help: "Press once to start, again to stop.", kind: { type: "chord" } },
  { path: "hotkeys.fix_last", section: "hotkeys", label: "Fix last dictation", help: "Opens the last text for a quick correction.", kind: { type: "chord" } },
  { path: "hotkeys.paste_last", section: "hotkeys", label: "Paste last again", kind: { type: "chord" } },
  { path: "hotkeys.language_hold", section: "hotkeys", label: "Hold to talk in your second language", help: "Records like Hold to talk, with the second language forced.", kind: { type: "chord" } },
  {
    path: "hotkeys.command",
    section: "hotkeys",
    label: "Command mode",
    help: "Select text, hold, and say what to do with it. Needs an AI provider.",
    kind: { type: "chord" },
  },
  {
    path: "hotkeys.method",
    section: "hotkeys",
    label: "Capture method",
    help: "Auto picks the best method System check found.",
    kind: { type: "method", options: ["XxHotkey", "Portal", "Evdev", "X11", "MacEventTap", "WinHook", "CompositorBind"] },
  },

  { path: "audio.input", section: "audio", label: "Microphone", kind: { type: "device", kind: "Mic" } },
  { path: "audio.cues", section: "audio", label: "Sound cues", help: "A soft click when recording starts and stops.", kind: bool },
  { path: "audio.pause_media", section: "audio", label: "Pause media while dictating", help: "Pauses players that support MPRIS (most Linux media apps and browsers)", kind: bool },

  { path: "stt.model", section: "stt", label: "Model", help: "Only downloaded models are listed. Manage them in Models.", kind: { type: "model" } },
  { path: "stt.language", section: "stt", label: "Language", kind: { type: "language" } },
  { path: "stt.compute", section: "stt", label: "Compute", kind: { type: "enum", options: opts(["Auto", "Auto"], ["Cpu", "CPU"], ["Gpu", "GPU"]) } },
  { path: "stt.incremental", section: "stt", label: "Decode while you speak", help: "Transcribes finished phrases while the key is held, so release-to-paste is near instant.", kind: bool },
  { path: "stt.alt_language", section: "stt", label: "Second language", help: "Used while the second-language hold key is down.", kind: { type: "language" } },
  { path: "stt.unload_after", section: "stt", label: "Free memory when idle", help: "Unloads the speech model after this long without dictation. The next key press reloads it while you speak.", kind: { type: "enum", options: opts(["Never", "Never"], ["Min5", "5 min"], ["Min15", "15 min"], ["Hour1", "1 hour"]) } },

  { path: "text.fillers", section: "text", label: "Remove filler words", help: "um, uh, you know", kind: bool },
  { path: "text.spoken_punctuation", section: "text", label: "Spoken punctuation", help: "Say “comma”, “period”, “new line”.", kind: bool },
  { path: "text.scratch_that", section: "text", label: "“Scratch that”", help: "Deletes the phrase before it.", kind: bool },

  { path: "text.cleanup.enabled", section: "cleanup", label: "Enable AI cleanup", kind: bool },
  { path: "text.cleanup.provider", section: "cleanup", label: "Provider", kind: { type: "provider" } },
  { path: "text.cleanup.model", section: "cleanup", label: "Model", kind: { type: "text", placeholder: "Provider default" } },
  { path: "text.cleanup.style", section: "cleanup", label: "Style", kind: { type: "enum", options: styles } },
  { path: "text.cleanup.prompts", section: "cleanup", label: "Prompts", help: "Named instructions. ${output} is the text, ${app} the app, ${vocabulary} your learned terms. Handy prompt files import as-is.", kind: { type: "prompts" } },
  { path: "text.cleanup.prompt", section: "cleanup", label: "Default prompt", help: "Built-in uses the Style above. Per-app overrides can pick another.", kind: { type: "promptSelect" } },

  { path: "output.mode", section: "output", label: "Delivery", kind: { type: "enum", options: opts(["Paste", "Paste"], ["Type", "Type it out"], ["ClipboardOnly", "Clipboard only"]) } },
  {
    path: "output.chord",
    section: "output",
    label: "Paste shortcut",
    help: "Auto uses Ctrl+Shift+V in terminals.",
    kind: { type: "enum", options: opts(["Auto", "Auto"], ["CtrlV", "Ctrl+V"], ["CtrlShiftV", "Ctrl+Shift+V"], ["ShiftInsert", "Shift+Insert"], ["CmdV", "Cmd+V"]) },
  },
  { path: "output.restore_clipboard", section: "output", label: "Restore clipboard after paste", kind: bool },
  { path: "output.prepend_space", section: "output", label: "Add a leading space", kind: bool },
  { path: "output.append_space", section: "output", label: "Add a trailing space", help: "Lets back-to-back dictations flow.", kind: bool },
  { path: "output.per_app", section: "output", label: "Per-app overrides", help: "Different paste shortcut, cleanup, style or prompt for one app.", kind: { type: "perApp" } },

  { path: "ui.theme", section: "ui", label: "Theme", kind: { type: "enum", options: opts(["System", "System"], ["Dark", "Dark"], ["Light", "Light"]) } },
  { path: "ui.overlay", section: "ui", label: "Show the recording pill", kind: bool },
  { path: "ui.overlay_position", section: "ui", label: "Pill position", kind: { type: "enum", options: opts(["Bottom", "Bottom"], ["Top", "Top"]) } },
  { path: "ui.reduced_motion", section: "ui", label: "Reduce motion", help: "Also follows your system setting.", kind: bool },

  { path: "history.retention", section: "history", label: "Keep history for", help: "Older entries are deleted daily and at startup. Starred entries are kept.", kind: { type: "enum", options: opts(["Days7", "7 days"], ["Days30", "30 days"], ["Days90", "90 days"], ["Forever", "Forever"]) } },
  { path: "history.keep_audio", section: "history", label: "Keep dictation audio", help: "Saves each dictation as a WAV (about 2 MB per minute) so Home can play or re-transcribe it.", kind: bool },

  { path: "meetings.mic", section: "meetings", label: "Microphone", kind: { type: "device", kind: "Mic" } },
  { path: "meetings.loopback", section: "meetings", label: "System audio", kind: { type: "device", kind: "Loopback" } },
  { path: "meetings.auto_transcribe", section: "meetings", label: "Transcribe when a recording stops", kind: bool },
  { path: "meetings.auto_summarize", section: "meetings", label: "Summarize after transcribing", kind: bool },
  { path: "meetings.auto_title", section: "meetings", label: "Generate a title", kind: bool },
  { path: "meetings.summary_provider", section: "meetings", label: "Summary provider", kind: { type: "provider" } },
  { path: "meetings.summary_model", section: "meetings", label: "Summary model", kind: { type: "text", placeholder: "Provider default" } },
  { path: "meetings.summary_prompt", section: "meetings", label: "Summary prompt", help: "Leave empty for the built-in prompt.", kind: { type: "text", nullable: true, multiline: true, placeholder: "Summarize decisions and action items…" } },
];

export const languages = ["en", "de", "fr", "es", "it", "pt", "nl", "pl", "tr", "ru", "uk", "ar", "hi", "ur", "ja", "ko", "zh"];

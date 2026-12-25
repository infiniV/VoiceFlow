/**
 * What Settings shows, and what became of every field that `Settings` in vf-core has or had. Settings.tsx draws the
 * rows. Settings.test.tsx fails when a field is missing here, listed twice, or points at a row that does not exist.
 * A test in vf-core reads the `path:` and `auto:` of each line below, so a field keeps to one line.
 */
export type GroupId = "keys" | "listening" | "writing" | "voiceflow" | "rare";

export const groups: { id: GroupId; title: string }[] = [
  { id: "keys", title: "Keys" },
  { id: "listening", title: "Listening" },
  { id: "writing", title: "Writing" },
  { id: "voiceflow", title: "VoiceFlow" },
  { id: "rare", title: "Rarely needed" },
];

type RowDef = {
  id: string;
  group: GroupId;
  label: string;
  /** Rows whose help depends on the settings write their own in Settings.tsx. */
  help?: string;
  /** What else people call it. The old names of the fields it holds are found too. */
  words: string;
};

const defs = [
  { id: "talk", group: "keys", label: "Talk", help: "Hold it and talk, or tap it once to start and again to finish.", words: "hotkey shortcut push to talk hands-free press hold tap start stop" },
  { id: "fix", group: "keys", label: "Fix the last one", help: "Opens your latest dictation, ready to correct or try again.", words: "hotkey shortcut correct edit retry" },

  { id: "microphone", group: "listening", label: "Microphone", words: "input device audio mic test level headset" },
  { id: "languages", group: "listening", label: "Languages you speak", words: "second language translate detect english" },
  { id: "model", group: "listening", label: "Speech model", words: "stt speech to text gpu cpu graphics card whisper parakeet cohere download engine" },

  { id: "fillers", group: "writing", label: "Leave out “um” and “uh”", words: "filler words uhm hmm" },
  { id: "commands", group: "writing", label: "Spoken commands", help: "Say “new paragraph” or “scratch that”.", words: "comma period new line delete" },
  { id: "rewrite", group: "writing", label: "Rewrite with AI", words: "llm gpt openai anthropic claude ollama groq api key grammar formal casual tidy prompt template summary" },

  { id: "sounds", group: "voiceflow", label: "Sounds", help: "One when it starts, a different one when it stops.", words: "audio beep click volume mute" },
  { id: "login", group: "voiceflow", label: "Start when I log in", words: "autostart startup boot" },
  { id: "look", group: "voiceflow", label: "Look", words: "appearance colour color dark light mode" },
  { id: "live", group: "voiceflow", label: "Show words while I talk", help: "The pill shows the last few. Turn it off if you share your screen.", words: "live preview text partial privacy transcript" },
  { id: "retention", group: "voiceflow", label: "Keep dictations for", help: "Older ones are deleted. Starred ones stay.", words: "delete privacy storage days" },
  { id: "recordings", group: "voiceflow", label: "Keep recordings for a day", help: "So you can play one back or try again. They stay on this computer. If no text came out, the recording is kept for a day either way.", words: "audio history privacy sound play save" },
  { id: "updates", group: "voiceflow", label: "Updates", help: "Looks once a day and gets a new version while you do nothing else. The request says only which version you have, and GitHub, where the files are, sees your internet address. A new version goes to a few people first. When it is your turn is decided on this computer and never sent. “Check now” gets it at once.", words: "upgrade new version release check download install" },
  { id: "offline", group: "voiceflow", label: "Stay offline", help: "VoiceFlow makes no connection at all. Dictation works as before. Downloading speech models, Rewrite with AI, summaries of meetings and looking for updates stop until you turn this off.", words: "network internet connection privacy private airplane local cloud" },

  { id: "paste", group: "rare", label: "Paste the last one again", words: "hotkey shortcut repeat" },
  { id: "pill", group: "rare", label: "Show the pill", words: "overlay indicator floating window bubble" },
  { id: "space", group: "rare", label: "Add a space after each dictation", words: "blank gap" },
  { id: "apps", group: "rare", label: "Apps that need something different", help: "Terminals are already handled.", words: "clipboard copy paste shortcut ctrl v terminal program exception" },
  { id: "older", group: "rare", label: "Choices from an older version", words: "clipboard advanced reset default legacy" },
  { id: "v1", group: "rare", label: "Copy from the older VoiceFlow", help: "Its dictations and meetings are added here. Nothing in the older one changes.", words: "import migrate v1 version 1 history transfer" },
  { id: "computer", group: "rare", label: "This computer", help: "What works here, and how to fix what doesn't.", words: "system check diagnostics wayland x11 permissions bug report version folder paths data logs" },
  { id: "setup", group: "rare", label: "Set up again", words: "onboarding welcome guide first run" },
  { id: "erase", group: "rare", label: "Erase everything", help: "Dictations, words, meetings, settings and saved keys. It asks about the speech models.", words: "reset delete clear privacy factory" },
] as const satisfies readonly RowDef[];

export type RowId = (typeof defs)[number]["id"];
export type Row = Omit<RowDef, "id"> & { id: RowId };
export const rows: readonly Row[] = defs;

export type Fate =
  /** A person sets it, on this row. */
  | { as: "shown"; row: RowId }
  /** The app decides. With `kept` it still follows a stored value other than `auto`, so its owner can see it and drop it. */
  | { as: "automatic"; decidedBy: string; kept?: { says: string; auto: string | boolean | null } }
  /** Gone from vf-core. A file that still has it loads. */
  | { as: "removed"; why: string };

/** `was` is the name in the old Settings page, which search still finds. */
export type Field = { path: string; was: string } & Fate;

export const fields: readonly Field[] = [
  { path: "general.onboarding_done", was: "Onboarding finished", as: "automatic", decidedBy: "Finishing setup. “Set up again” opens it." },
  { path: "general.launch_at_login", was: "Launch at login", as: "shown", row: "login" },
  { path: "general.learning", was: "Learn from corrections", as: "automatic", decidedBy: "Always on. It asks before it uses a word." },
  { path: "general.updates", was: "Automatic updates", as: "shown", row: "updates" },
  { path: "general.offline", was: "Offline mode", as: "shown", row: "offline" },

  { path: "hotkeys.hold", was: "Dictation key", as: "shown", row: "talk" },
  { path: "hotkeys.toggle", was: "Toggle recording", as: "shown", row: "talk" },
  { path: "hotkeys.fix_last", was: "Fix last dictation", as: "shown", row: "fix" },
  { path: "hotkeys.paste_last", was: "Paste last again", as: "shown", row: "paste" },
  { path: "hotkeys.language_hold", was: "Dictation key for your second language", as: "shown", row: "languages" },
  { path: "hotkeys.method", was: "Capture method", as: "automatic", decidedBy: "The first way that works on this desktop.", kept: { says: "one fixed way of hearing your key", auto: "Auto" } },
  { path: "hotkeys.command", was: "Command mode", as: "removed", why: "Command mode is gone." },

  { path: "audio.input", was: "Microphone", as: "shown", row: "microphone" },
  { path: "audio.cues", was: "Sound cues", as: "shown", row: "sounds" },
  { path: "audio.pause_media", was: "Pause media", as: "removed", why: "Music is left alone." },

  { path: "stt.model", was: "Model", as: "shown", row: "model" },
  { path: "stt.language", was: "Language", as: "shown", row: "languages" },
  { path: "stt.alt_language", was: "Second language", as: "shown", row: "languages" },
  { path: "stt.compute", was: "Compute", as: "automatic", decidedBy: "The graphics card if it can, or else the processor.", kept: { says: "a fixed choice between graphics card and processor", auto: "Auto" } },
  { path: "stt.unload_after", was: "Free memory when idle", as: "automatic", decidedBy: "After 15 minutes without a dictation.", kept: { says: "your own time before the speech model leaves memory", auto: "Min15" } },
  { path: "stt.incremental", was: "Decode while speaking", as: "removed", why: "It always does." },

  { path: "text.fillers", was: "Remove filler words", as: "shown", row: "fillers" },
  { path: "text.spoken_punctuation", was: "Spoken punctuation", as: "shown", row: "commands" },
  { path: "text.scratch_that", was: "“Scratch that”", as: "shown", row: "commands" },
  { path: "text.file_names", was: "File names from your project", as: "automatic", decidedBy: "The switch on the Words page." },
  { path: "text.cleanup.enabled", was: "Enable AI cleanup", as: "shown", row: "rewrite" },
  { path: "text.cleanup.provider", was: "Provider", as: "shown", row: "rewrite" },
  { path: "text.cleanup.model", was: "Cleanup model", as: "automatic", decidedBy: "Picking a service, or pressing Check, asks it which models it has." },
  { path: "text.cleanup.style", was: "Style", as: "shown", row: "rewrite" },
  { path: "text.cleanup.instruction", was: "Your instruction", as: "shown", row: "rewrite" },
  { path: "text.cleanup.prompts", was: "Prompts", as: "removed", why: "The one that was selected became the instruction." },
  { path: "text.cleanup.prompt", was: "Default prompt", as: "removed", why: "The one that was selected became the instruction." },

  { path: "output.mode", was: "Delivery", as: "automatic", decidedBy: "It pastes, and copies when it can't.", kept: { says: "only copying, never pasting", auto: "Paste" } },
  { path: "output.chord", was: "Paste shortcut", as: "automatic", decidedBy: "Ctrl Shift V in terminals, Ctrl V elsewhere.", kept: { says: "your own paste shortcut", auto: "Auto" } },
  { path: "output.restore_clipboard", was: "Restore clipboard after paste", as: "automatic", decidedBy: "Always.", kept: { says: "leaving each dictation on the clipboard", auto: true } },
  { path: "output.prepend_space", was: "Add a leading space", as: "automatic", decidedBy: "Never.", kept: { says: "a space before each dictation", auto: false } },
  { path: "output.append_space", was: "Add a trailing space", as: "shown", row: "space" },
  { path: "output.per_app", was: "Per-app overrides", as: "shown", row: "apps" },

  { path: "ui.theme", was: "Theme", as: "shown", row: "look" },
  { path: "ui.overlay", was: "Show the recording pill", as: "shown", row: "pill" },
  { path: "ui.overlay_position", was: "Pill position", as: "shown", row: "pill" },
  { path: "ui.live_words", was: "Live words in the pill", as: "shown", row: "live" },
  { path: "ui.reduced_motion", was: "Reduce motion", as: "automatic", decidedBy: "The system's own setting.", kept: { says: "no motion, whatever the system says", auto: false } },

  { path: "history.retention", was: "Keep history for", as: "shown", row: "retention" },
  { path: "history.keep_audio", was: "Keep dictation audio", as: "shown", row: "recordings" },

  { path: "meetings.mic", was: "Meeting microphone", as: "automatic", decidedBy: "Picked on the recording page." },
  { path: "meetings.loopback", was: "System audio", as: "automatic", decidedBy: "Picked on the recording page." },
  { path: "meetings.auto_transcribe", was: "Transcribe when a recording stops", as: "automatic", decidedBy: "Always.", kept: { says: "not writing meetings down by themselves", auto: true } },
  { path: "meetings.auto_summarize", was: "Summarize after transcribing", as: "automatic", decidedBy: "Only when you press Summarize.", kept: { says: "a summary after every meeting", auto: false } },
  { path: "meetings.auto_title", was: "Generate a title", as: "automatic", decidedBy: "Always, with the summary.", kept: { says: "no titles for meetings", auto: true } },
  { path: "meetings.summary_provider", was: "Summary provider", as: "automatic", decidedBy: "The service under Rewrite with AI.", kept: { says: "a separate service for meeting summaries", auto: null } },
  { path: "meetings.summary_model", was: "Summary model", as: "automatic", decidedBy: "The model for that service.", kept: { says: "your own model for meeting summaries", auto: "" } },
  { path: "meetings.summary_prompt", was: "Summary prompt", as: "automatic", decidedBy: "The built-in one.", kept: { says: "your own instruction for meeting summaries", auto: null } },
];

const plain = (s: string) => s.toLowerCase().replace(/[-\s]+/g, " ").trim();

const haystack = new Map<RowId, string>(
  rows.map((r) => [r.id, plain([r.label, r.help, r.words, ...fields.flatMap((f) => (f.as === "shown" && f.row === r.id ? [f.was] : []))].join(" "))]),
);

/** Every word of the query, in any order, in the name, the help, or a name people used before. */
export function matches(id: RowId, query: string): boolean {
  const text = haystack.get(id)!;
  return plain(query).split(" ").every((word) => text.includes(word));
}

/** The speech languages offered when a model does not say which it knows. */
export const languages = ["en", "de", "fr", "es", "it", "pt", "nl", "pl", "tr", "ru", "uk", "ar", "hi", "ur", "ja", "ko", "zh"];

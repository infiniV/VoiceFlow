import { events } from "@/lib/bindings";
import { marks, textOf } from "@/dashboard/takes";
import { deepMerge } from "@/lib/merge";
import type {
  DictionaryEntry_Serialize,
  MockCommandHandlers,
  ModelRow_Serialize,
  Recording_Serialize,
  Settings_Deserialize,
  Settings_Serialize,
  Suggestion,
  UpdateState,
} from "@/lib/bindings";
import {
  capabilitiesFixture,
  cutShortFixture,
  devicesFixture,
  dictionaryFixture,
  historyFixture,
  metricsFixture,
  modelsFixture,
  pathsFixture,
  providersFixture,
  recordingsFixture,
  reportFixture,
  segmentsFixture,
  settingsFixture,
  statsFixture,
  suggestionsFixture,
  updatesFixture,
} from "@/mock/fixtures";
import { pillShown } from "@/mock/pill";

export function learnFromEdit(before: string, after: string, nextId: () => number): Suggestion[] {
  const a = before.split(/\s+/);
  const b = after.split(/\s+/);
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  let j = 0;
  while (j < a.length - i && j < b.length - i && a[a.length - 1 - j] === b[b.length - 1 - j]) j++;
  const heard = a.slice(i, a.length - j).join(" ").replace(/[.,!?]$/, "");
  const term = b.slice(i, b.length - j).join(" ").replace(/[.,!?]$/, "");
  if (!heard || !term || heard === term || term.split(" ").length > 3) return [];
  return [{ id: nextId(), entry: nextId(), heard, term }];
}

/** What vf-net says. */
export const OFFLINE = "“Stay offline” is on in Settings, so VoiceFlow did not use the network.";

export type MockOptions = {
  live?: boolean;
  onboarded?: boolean;
  modelReady?: boolean;
  /** No words and no meetings yet. */
  empty?: boolean;
  /** "asked": every suggestion has its answer. */
  words?: "asked";
  /** "full": a disk got full, in the list and while recording. "quiet": the call side stays silent. */
  meeting?: "full" | "quiet";
  history?: ReturnType<typeof historyFixture>;
  settings?: Settings_Deserialize;
  notes?: string;
  /** What the last start says about the user's files. */
  notices?: string[];
  /** VoiceFlow 1's history is still there to copy. */
  v1?: boolean;
  /** The last run ended in a crash. */
  crashed?: boolean;
  /** What the updater found. */
  update?: UpdateState;
};

export function createMockHandlers(opts: MockOptions = {}): Partial<MockCommandHandlers> {
  const live = opts.live ?? false;
  let v1 = opts.v1 ?? false;
  let updates = updatesFixture(opts.update);
  let settings: Settings_Serialize = deepMerge(settingsFixture(), opts.settings);
  if (opts.onboarded === false) settings.general.onboarding_done = false;
  let history = opts.history ?? historyFixture();
  let dictionary = opts.empty ? [] : dictionaryFixture();
  let suggestions = opts.empty || opts.words === "asked" ? [] : suggestionsFixture();
  let models: ModelRow_Serialize[] = modelsFixture();
  if (opts.modelReady === false) models = models.map((m) => (m.spec.id === settings.stt.model ? { ...m, status: "Missing" } : m));
  let providers = providersFixture();
  let recordings: Recording_Serialize[] = opts.empty ? [] : recordingsFixture().map((r) => ({ ...r, notes: opts.notes ?? r.notes }));
  if (opts.meeting === "full") recordings = [cutShortFixture(), ...recordings];
  let seq = 100;
  const nextId = () => ++seq;
  let meeting: { id: number; started: number; pausedAt: number | null; pausedMs: number; timer?: ReturnType<typeof setInterval> } | null = null;
  let micTimer: ReturnType<typeof setInterval> | undefined;
  const downloads = new Map<string, ReturnType<typeof setInterval>>();

  const setStatus = (id: string, status: ModelRow_Serialize["status"]) => {
    models = models.map((m) => (m.spec.id === id ? { ...m, status } : m));
    void events.modelEvent.emit({ id, status });
  };

  /** Every request of the app goes through one client, which refuses with this. */
  const online = () => {
    if (settings.general.offline) throw { code: "offline", message: OFFLINE };
  };

  const startDownload = (id: string) => {
    online();
    const row = models.find((m) => m.spec.id === id);
    if (!row) throw { code: "not_found", message: `No model ${id}` };
    const total = row.spec.bytes;
    let done = typeof row.status === "object" && row.status.Downloading ? row.status.Downloading.done : 0;
    // Like the app, no event before the first bytes.
    models = models.map((m) => (m.spec.id === id ? { ...m, status: { Downloading: { done, total, bps: 0 } } } : m));
    if (!live) return;
    clearInterval(downloads.get(id));
    downloads.set(
      id,
      setInterval(() => {
        const bps = 22_000_000 + Math.random() * 6_000_000;
        done = Math.min(total, done + bps / 10);
        if (done >= total) {
          clearInterval(downloads.get(id));
          downloads.delete(id);
          setStatus(id, "Ready");
        } else {
          setStatus(id, { Downloading: { done, total, bps } });
        }
      }, 100),
    );
  };

  if (live) {
    for (const m of models) if (typeof m.status === "object" && "Downloading" in m.status) setTimeout(() => startDownload(m.spec.id), 50);
  }

  const meetingElapsed = () => {
    if (!meeting) return 0;
    const now = meeting.pausedAt ?? Date.now();
    return now - meeting.started - meeting.pausedMs;
  };

  return {
    getSettings: () => settings,
    setSettings: ({ settings: next }) => {
      settings = deepMerge(settings, next);
      return settings;
    },
    getCapabilities: () => capabilitiesFixture(),
    openSystemSettings: () => null,
    allowPaste: () => true,
    engineInfo: () => {
      const loaded = models.find((m) => m.selected && m.status === "Ready");
      return loaded ? { model: loaded.spec.id, backend: "vulkan:NVIDIA GeForce RTX 3060 Laptop GPU", load_ms: 812 } : null;
    },
    getPaths: () => pathsFixture(),
    notices: () => opts.notices ?? [],
    v1Waiting: () => v1,
    importV1: () => {
      v1 = false;
      return { dictations: 214, meetings: 1 };
    },
    crashedBefore: () => opts.crashed ?? false,
    reportText: () => reportFixture(),
    reportSave: () => null,
    updates: () => updates,
    updateCheck: () => {
      online();
      updates = updatesFixture(opts.update ?? "Nothing");
      void events.updateEvent.emit(updates);
      return null;
    },
    updateInstall: () => null,
    resetAll: ({ confirm, models: too }) => {
      if (confirm !== "RESET") throw { code: "confirm", message: "Type RESET to confirm" };
      settings = settingsFixture();
      settings.general.onboarding_done = false;
      history = [];
      dictionary = [];
      suggestions = [];
      recordings = [];
      providers = providersFixture();
      if (too) models = models.map((m) => ({ ...m, status: "Missing" }));
      return { left: [] };
    },
    dictationStart: () => null,
    dictationStop: () => null,
    dictationCancel: () => null,
    pasteLast: () => null,
    pillState: () => pillShown(),
    listDevices: () => devicesFixture().filter((d) => d.kind === "Mic"),
    micTest: ({ on }) => {
      clearInterval(micTimer);
      if (on && live) {
        let t = 0;
        micTimer = setInterval(() => {
          t += 1;
          void events.levelEvent.emit({ rms: Math.abs(Math.sin(t / 4)) * 0.6 + Math.random() * 0.2 });
        }, 33);
      }
      return null;
    },
    listModels: () => models,
    downloadModel: ({ id }) => {
      startDownload(id);
      return null;
    },
    cancelDownload: ({ id }) => {
      clearInterval(downloads.get(id));
      downloads.delete(id);
      setStatus(id, "Missing");
      return null;
    },
    deleteModel: ({ id }) => {
      setStatus(id, "Missing");
      return null;
    },
    selectModel: ({ id }) => {
      models = models.map((m) => ({ ...m, selected: m.spec.id === id }));
      settings = { ...settings, stt: { ...settings.stt, model: id } };
      return null;
    },
    importModelFile: ({ path }) => {
      const name = path.split("/").pop() ?? path;
      const row: ModelRow_Serialize = {
        spec: { ...modelsFixture()[1].spec, id: name.replace(/\.\w+$/, ""), name: `Imported: ${name}`, file: name, url: `file://${path}`, role: "Aux" },
        status: "Ready",
        selected: false,
      };
      models = [...models, row];
      return row;
    },
    historyList: ({ query }) => {
      const terms = query.search?.trim().split(/\s+/).filter(Boolean) ?? [];
      const hits = history.filter((h) => terms.every((q) => marks(textOf(h), q).some((m) => m.hit)));
      return { items: hits.slice(query.offset, query.offset + query.limit), total: hits.length };
    },
    historyEdit: ({ id, fin }) => {
      const rec = history.find((h) => h.id === id);
      if (!rec) throw { code: "not_found", message: "No such dictation" };
      history = history.map((h) => (h.id === id ? { ...h, fin } : h));
      const learned = learnFromEdit(rec.fin ?? rec.pasted, fin, nextId);
      suggestions = [...learned, ...suggestions];
      return learned;
    },
    historyDelete: ({ id }) => {
      history = history.filter((h) => h.id !== id);
      return null;
    },
    stats: () => statsFixture(history),
    learningMetrics: () => ({ ...metricsFixture(history), candidates: suggestions.length, active_rules: dictionary.filter((d) => d.status === "Active").length }),
    dictionaryList: () => dictionary,
    dictionaryUpsert: ({ entry }) => {
      const saved: DictionaryEntry_Serialize = {
        expansion: null,
        last_used_at: null,
        ...entry,
        id: entry.id > 0 ? entry.id : nextId(),
      };
      dictionary = dictionary.some((d) => d.id === saved.id) ? dictionary.map((d) => (d.id === saved.id ? saved : d)) : [...dictionary, saved];
      return saved;
    },
    dictionarySetStatus: ({ id, status }) => {
      dictionary = dictionary.map((d) => (d.id === id ? { ...d, status } : d));
      return null;
    },
    dictionaryDelete: ({ id }) => {
      dictionary = dictionary.filter((d) => d.id !== id);
      return null;
    },
    suggestionsList: () => suggestions,
    suggestionAnswer: ({ id, yes }) => {
      const s = suggestions.find((x) => x.id === id);
      if (!s) throw { code: "internal", message: "This suggestion was already answered" };
      suggestions = suggestions.filter((x) => x.id !== id);
      const word: DictionaryEntry_Serialize = {
        id: s.entry,
        term: s.term,
        heard_as: [s.heard],
        kind: "Replacement",
        expansion: null,
        apps: [],
        source: "HistoryEdit",
        status: yes ? "Active" : "Rejected",
        stt_bias: true,
        case_sensitive: false,
        hits: 0,
        misses: 1,
        created_at: new Date().toISOString(),
        last_used_at: null,
      };
      dictionary = [...dictionary.filter((d) => d.id !== word.id), word];
      return word;
    },
    providersList: () => providers,
    providerUpsert: ({ provider, apiKey }) => {
      const row = { provider: { default_model: null, ...provider }, has_key: Boolean(apiKey), preset: false };
      providers = providers.some((p) => p.provider.id === provider.id)
        ? providers.map((p) => (p.provider.id === provider.id ? { ...row, has_key: row.has_key || p.has_key, preset: p.preset } : p))
        : [...providers, row];
      return null;
    },
    providerDelete: ({ id }) => {
      providers = providers.filter((p) => p.provider.id !== id);
      return null;
    },
    providerTest: () => {
      online();
      return 182;
    },
    providerModels: ({ id }) => {
      online();
      return id === "ollama" ? ["qwen3:4b", "llama3.2:3b"] : id === "anthropic" ? ["claude-haiku-5-5"] : ["gpt-5-mini", "gpt-5"];
    },
    meetingSources: () => devicesFixture(),
    meetingStart: ({ mic, loopback }) => {
      const id = nextId();
      meeting = { id, started: Date.now(), pausedAt: null, pausedMs: 0 };
      if (live) {
        let t = 0;
        meeting.timer = setInterval(() => {
          if (!meeting) return;
          t += 1;
          const paused = meeting.pausedAt !== null;
          const quiet = opts.meeting === "quiet";
          const full = opts.meeting === "full" && t > 30;
          // Turns of a few seconds, with the swell of speech in them.
          const voice = (on: boolean, k: number) => (paused || full || !on ? 0 : 0.03 + Math.abs(Math.sin(t / k)) * 0.12);
          const mine = Math.sin(t / 25) > -0.2;
          void events.meetingEvent.emit({
            id,
            state: full ? "OutOfSpace" : paused ? "Paused" : "Recording",
            elapsed_ms: meetingElapsed() + 767_000,
            level_l: mic === null ? null : voice(mine, 3),
            level_r: loopback === null ? null : voice(!quiet && !mine, 4),
            call_quiet: quiet && !paused,
          });
          if (full) {
            clearInterval(meeting.timer);
            recordings = [cutShortFixture(), ...recordings];
            meeting = null;
          }
        }, 100);
      }
      return id;
    },
    meetingPause: () => {
      if (meeting && meeting.pausedAt === null) meeting.pausedAt = Date.now();
      return null;
    },
    meetingResume: () => {
      if (meeting && meeting.pausedAt !== null) {
        meeting.pausedMs += Date.now() - meeting.pausedAt;
        meeting.pausedAt = null;
      }
      return null;
    },
    meetingStop: () => {
      if (!meeting) throw { code: "not_recording", message: "No meeting in progress" };
      clearInterval(meeting.timer);
      const now = new Date().toISOString();
      const rec: Recording_Serialize = {
        id: meeting.id,
        title: null,
        audio_path: `${pathsFixture().recordings}/${meeting.id}.wav`,
        duration_ms: meetingElapsed(),
        channels: 2,
        sources: ["Mic", "Loopback"],
        state: "Finished",
        transcript: settings.meetings.auto_transcribe ? "Queued" : "Idle",
        summary: "Idle",
        summary_text: null,
        notes: null,
        created_at: now,
        updated_at: now,
        imported_from_v1: false,
      };
      recordings = [rec, ...recordings];
      meeting = null;
      return rec;
    },
    recordingsList: () => recordings,
    recordingGet: ({ id }) => {
      const recording = recordings.find((r) => r.id === id);
      if (!recording) throw { code: "not_found", message: "No such recording" };
      return { recording, segments: recording.transcript === "Done" ? segmentsFixture() : [] };
    },
    recordingUpdate: ({ id, title, notes }) => {
      recordings = recordings.map((r) => (r.id === id ? { ...r, title: title ?? r.title, notes: notes ?? r.notes } : r));
      return recordings.find((r) => r.id === id)!;
    },
    recordingDelete: ({ id }) => {
      recordings = recordings.filter((r) => r.id !== id);
      return null;
    },
    recordingTranscribe: ({ id }) => {
      recordings = recordings.map((r) => (r.id === id ? { ...r, transcript: "Queued" } : r));
      void events.jobEvent.emit({ id, kind: "Transcribe", state: "Queued" });
      if (live) {
        let p = 0;
        const timer = setInterval(() => {
          p += 0.2;
          const state = p >= 1 ? ("Done" as const) : { Running: { progress: p } };
          recordings = recordings.map((r) => (r.id === id ? { ...r, transcript: state } : r));
          void events.jobEvent.emit({ id, kind: "Transcribe", state });
          if (p >= 1) clearInterval(timer);
        }, 500);
      }
      return null;
    },
    recordingSummarize: ({ id }) => {
      online();
      const text = "## Summary\n- The team agreed to ship on the 30th.\n- Release notes are due Monday.";
      recordings = recordings.map((r) => (r.id === id ? { ...r, summary: "Done", summary_text: text } : r));
      void events.jobEvent.emit({ id, kind: "Summarize", state: "Done" });
      return null;
    },
    recordingCancelJob: ({ id }) => {
      recordings = recordings.map((r) => (r.id === id ? { ...r, transcript: "Idle" } : r));
      void events.jobEvent.emit({ id, kind: "Transcribe", state: "Idle" });
      return null;
    },
    recordingExport: ({ id, format }) => `${pathsFixture().exports}/recording-${id}.${format.toLowerCase()}`,
    recordingImport: ({ path }) => {
      const now = new Date().toISOString();
      const rec: Recording_Serialize = { ...recordingsFixture()[2], id: nextId(), title: path.split("/").pop() ?? null, audio_path: path, imported_from_v1: false, created_at: now, updated_at: now };
      recordings = [rec, ...recordings];
      return rec;
    },
    openDashboard: () => null,
    quit: () => null,
    fixLastApply: ({ id, fin }) => {
      const rec = history.find((h) => h.id === id);
      if (!rec) throw { code: "not_found", message: "No such dictation" };
      history = history.map((h) => (h.id === id ? { ...h, fin } : h));
      const learned = learnFromEdit(rec.fin ?? rec.pasted, fin, nextId);
      suggestions = [...learned, ...suggestions];
      return learned;
    },
    historySetSaved: ({ id, saved }) => {
      if (!history.some((h) => h.id === id)) throw { code: "not_found", message: "dictation not found" };
      history = history.map((h) => (h.id === id ? { ...h, saved } : h));
      return null;
    },
    historyRetentionPreview: ({ retention }) => {
      const days = { Days7: 7, Days30: 30, Days90: 90, Forever: null }[retention];
      if (days == null) return 0;
      const cutoff = Date.now() - days * 86_400_000;
      return history.filter((h) => !h.saved && Date.parse(h.created_at) < cutoff).length;
    },
    historyRetranscribe: ({ id }) => {
      const rec = history.find((h) => h.id === id);
      if (!rec) throw { code: "not_found", message: "dictation not found" };
      if (!rec.has_audio) throw { code: "no_audio", message: "this dictation has no saved audio" };
      const text = rec.raw.replace("cooper net ease", "Kubernetes") || "Text from the second try.";
      if (!rec.pasted) {
        const kept = { raw: text, after_rules: text, pasted: text, outcome: { Kept: { why: "Retry" as const } } };
        history = history.map((h) => (h.id === id ? { ...h, ...kept } : h));
      }
      return text;
    },
    historyAudio: ({ id }) => (history.find((h) => h.id === id)?.has_audio ? `${pathsFixture().takes}/${id}.wav` : null),
  };
}

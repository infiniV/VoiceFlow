import { useEffect, useReducer, useRef, useState } from "react";
import { commands, events } from "@/lib/bindings";
import type { CapabilityReport_Serialize, CheckRow_Serialize, Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { ChordInput } from "@/dashboard/components/ChordInput";
import { Fix } from "@/dashboard/components/Fix";
import { Action, Button, Keys, Switch, TextArea } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { start, step, waitsForModel } from "@/dashboard/routes/onboarding/firstTake";
import type { FirstTake, Written } from "@/dashboard/routes/onboarding/firstTake";
import { useKeys } from "@/dashboard/routes/settings/keys";
import { textOf } from "@/dashboard/takes";

/** A paste that has not reached the box after this long went somewhere else. */
const LAND_MS = 2_000;
const HINT_MS = 15_000;

type Props = {
  settings: Settings_Serialize;
  save: (p: Settings_Deserialize) => Promise<Settings_Serialize | null>;
  /** The user spoke and was heard in step 2. */
  heard: boolean;
  modelReady: boolean;
  /** Setup has done its job: it is not shown again. */
  onPassed: () => void;
  onDone: () => void;
  onBack: () => void;
};

/** A take's row. The newest ones are enough: this is a first run. */
async function newest() {
  return (await commands.historyList({ search: null, offset: 0, limit: 20 })).items;
}

/** Step 3: a real dictation, through the real key, into a real text box. `firstTake.ts` decides when it passes. */
export function Try({ settings, save, heard, modelReady, onPassed, onDone, onBack }: Props) {
  const [take, tell] = useReducer(step, start);
  const [text, setText] = useState("");
  const [skipped, setSkipped] = useState(false);
  const [hint, setHint] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const report = useLoad(() => commands.getCapabilities());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));
  const { setTalk } = useKeys(settings, save, report.reload);

  useEvent(events.phaseEvent, (phase) => {
    // The paste goes where the cursor is.
    if (typeof phase === "object" && phase.Recording) box.current?.focus();
    tell({ type: "phase", phase });
  });
  useEvent(events.deliveredEvent, (e) => tell({ type: "delivered", ...e }));
  useEvent(events.takeEvent, ({ id, outcome }) => tell({ type: "ended", id, outcome }));

  // Dictations from before the window was closed, which still wait for the speech model.
  useEffect(() => {
    newest().then(
      (rows) => tell({ type: "found", ids: rows.flatMap((r) => (r.id !== null && r.has_audio && waitsForModel(r.outcome) ? [r.id] : [])) }),
      () => {},
    );
  }, []);
  const { fetch, written, now } = take;
  useEffect(() => {
    if (fetch === null) return;
    const got = (text: string) => tell({ type: "fetched", id: fetch, text });
    newest().then(
      (rows) => {
        const row = rows.find((r) => r.id === fetch);
        got(row ? textOf(row) : "");
      },
      () => got(""),
    );
  }, [fetch]);
  useEffect(() => {
    if (now.is !== "landing") return;
    const timer = setTimeout(() => tell({ type: "waited" }), LAND_MS);
    return () => clearTimeout(timer);
  }, [now]);

  const [shown, setShown] = useState<Written | null>(null);
  if (written !== shown) {
    setShown(written);
    // A paste is in the box already. Anything else is put there.
    if (written && !text.includes(written.text.trim())) setText(written.text);
  }
  const passed = written !== null;
  const told = useRef(onPassed);
  useEffect(() => {
    told.current = onPassed;
  });
  useEffect(() => {
    if (passed) told.current();
  }, [passed]);

  useEffect(() => {
    const timer = setTimeout(() => setHint(true), HINT_MS);
    return () => clearTimeout(timer);
  }, []);

  const row = (name: string) => report.data?.rows.find((r) => r.capability === name);
  const key = row("hotkey");
  const paste = row("paste");
  const talk = settings.hotkeys.hold ?? settings.hotkeys.toggle;
  // The desktop cannot say when the key is let go, and nothing can be done about it.
  const tapOnly = !settings.hotkeys.hold || (key?.state === "Degraded" && !key.fix);
  const setUpKey = !take.key && !!key?.fix;
  // Some desktops can only be asked for a key that types something or an F key, not for Ctrl and Super alone.
  const byLine = key?.method === "CompositorBind";
  const cannotAsk = !take.key && (key?.method === "Portal" || byLine) && key.state === "Degraded" && !key.fix && !!talk?.every((k) => typeof k === "string");
  const login = (
    <label className="inline-flex items-center gap-3">
      <Switch label="Start when I log in" checked={settings.general.launch_at_login} onChange={(launch_at_login) => void save({ general: { launch_at_login } })} />
      <span aria-hidden="true">Start when I log in</span>
    </label>
  );

  if (skipped && !passed) {
    return (
      <>
        <h1 className="hero">Not tried yet.</h1>
        <div>
          <p className="lead">Nobody has checked these on this computer:</p>
          <ul className="unchecked">
            {!take.key && <li>that your key reaches VoiceFlow{key?.fix ? ". This desktop needs a change for it first" : ""}</li>}
            {!heard && <li>that your microphone hears you</li>}
            <li>that the speech model writes what you say{modelReady ? "" : ". It isn't here yet"}</li>
            <li>{paste?.state === "Missing" ? "pasting, which doesn't work here: you paste the copied text yourself" : "that pasting works in your apps"}</li>
          </ul>
        </div>
        <div className="acts">
          <Button variant="main" big onClick={onDone}>
            Open VoiceFlow
          </Button>
          <Action onClick={() => setSkipped(false)}>Go back and try</Action>
          {login}
        </div>
      </>
    );
  }

  return (
    <>
      <h1 className="hero">
        {passed ? (
          "That's all there is to it."
        ) : cannotAsk ? (
          "First, pick another key."
        ) : (
          <>
            {tapOnly ? "Tap" : "Hold"} <Keys chord={talk} /> and say a sentence.
          </>
        )}
      </h1>
      {!passed && cannotAsk ? (
        <div className="note bad">
          <p>{key.why}</p>
          <p className="small soft">{byLine ? "F9 works here, with one line in your desktop's settings file. VoiceFlow shows it next." : "F9 works here. You can hold it or tap it."}</p>
        </div>
      ) : !passed && setUpKey ? (
        <NeedsChange row={key} report={report.data} />
      ) : (
        <div className="grid gap-3">
          <TextArea
            ref={box}
            data-start
            autoFocus
            className="try"
            aria-label="Your words appear here"
            placeholder="Your words appear here."
            value={text}
            onChange={(e) => setText(e.target.value)}
            onPaste={(e) => tell({ type: "paste", text: e.clipboardData.getData("text") })}
          />
          {!(passed && now.is === "waiting") && (
            <p role="status" className={now.is === "nothing" || now.is === "elsewhere" ? "alert" : undefined}>
              {statusOf(take, tapOnly)}
            </p>
          )}
          {!passed && tapOnly && key?.state === "Degraded" && <p className="small soft">{key.why}</p>}
          {!passed && paste?.state === "Missing" && (
            <div className="grid gap-2">
              <p className="small soft">{paste.why}</p>
              <LetItPaste paste={paste} />
            </div>
          )}
          {!passed && hint && !take.key && <p className="small">Nothing happens when you press it? Another program may use this key. Pick another one.</p>}
        </div>
      )}
      {passed && (
        <>
          {written.how !== "pasted" && <NotPasted how={written.how} why={written.why} paste={paste} />}
          <p className="lead">
            It works the same in every app, and in your agent's prompt. For a long one, tap <Keys chord={talk} /> to start and tap it again to finish.
          </p>
        </>
      )}
      <div className="acts">
        {passed ? (
          <>
            <Button variant="main" big onClick={onDone}>
              Done
            </Button>
            {login}
          </>
        ) : (
          <>
            {cannotAsk && (
              <Button variant="main" big data-start onClick={() => setTalk([{ F: 9 }])}>
                Use F9
              </Button>
            )}
            <ChordInput required ask="Use another key" label="Talk" value={talk} onChange={setTalk} />
            <Action aria-describedby="skipping" onClick={() => setSkipped(true)}>
              Skip
            </Action>
            <Action onClick={onBack}>Back</Action>
            <span id="skipping" className="small soft">
              Skipping leaves your key, the speech model and pasting unchecked.
            </span>
          </>
        )}
      </div>
    </>
  );
}

function statusOf({ now }: FirstTake, tapOnly: boolean): string {
  switch (now.is) {
    case "waiting":
      return tapOnly ? "Tap it again when you're done." : "Let go when you're done.";
    case "listening":
      return tapOnly ? "Listening. Tap it again when you're done." : "Listening. Let go when you're done, or tap again if you tapped it.";
    case "writing":
    case "landing":
      return "Writing it down…";
    case "kept":
      return "It's kept. It's written down here as soon as the speech model is ready.";
    case "elsewhere":
      return `VoiceFlow wrote “${now.text.trim()}”, but it landed somewhere else. Click into the box and try again.`;
    case "nothing":
      return `${now.says} Try again.`;
  }
}

/**
 * What this desktop needs before it passes the key on. When a desktop needs nothing any more, `report` has no fix and
 * this is never drawn.
 */
function NeedsChange({ row, report }: { row: CheckRow_Serialize; report: CapabilityReport_Serialize | undefined }) {
  const session = report?.caps.session;
  const compositor = typeof session === "object" ? session.Wayland?.compositor : undefined;
  const who = typeof compositor === "string" ? compositor : "This desktop";
  return (
    <div className="note bad">
      <h2>{who} needs one change first</h2>
      <p>{row.why}</p>
      <Fix fix={row.fix!} />
      <p className="small soft">Then press your key. This page goes on when VoiceFlow hears it.</p>
    </div>
  );
}

const NOT_PASTED = {
  copied: "That one was copied, not pasted.",
  part: "Only the first part was pasted.",
  late: "That one waited for the speech model, so it wasn't pasted.",
};

function NotPasted({ how, why, paste }: { how: keyof typeof NOT_PASTED; why?: string; paste: CheckRow_Serialize | undefined }) {
  if (paste?.state === "Missing") {
    return (
      <div className="note">
        <p>{paste.why} In most apps that is Ctrl V, in most terminals Ctrl Shift V.</p>
        <LetItPaste paste={paste} />
      </div>
    );
  }
  return (
    <div className="note">
      <p>
        {NOT_PASTED[how]} {why && `${why} `}Dictate once more into the box to see that pasting works here.
      </p>
    </div>
  );
}

/** A button to press is shown. A command to run stays folded: dictation works without it. */
function LetItPaste({ paste: { fix } }: { paste: CheckRow_Serialize }) {
  if (!fix) return null;
  if (fix.Allow) return <Fix fix={fix} />;
  return (
    <details>
      <summary className="act">Let it paste by itself</summary>
      <div className="mt-3">
        <Fix fix={fix} />
      </div>
    </details>
  );
}

import { useState } from "react";
import { commands } from "@/lib/bindings";
import { dayLabel, plural, timeOfDay, words } from "@/lib/format";
import type { Playing } from "@/dashboard/player";
import { excerpt, isLong, isRunning, marks, mmss, paragraphs, recordingNote, textOf, whatHappened, whereItWent, wordDiff } from "@/dashboard/takes";
import type { Take } from "@/dashboard/takes";
import { Action, Button, Select, TextArea } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";

/** Another go at a take's recording. `text` is what came out; a take without text keeps it by itself. */
export type Try = { busy: boolean; text?: string; error?: string };

export type TakeActions = {
  copy: (text: string) => void;
  edit: () => void;
  type: (draft: string) => void;
  save: () => void;
  cancel: () => void;
  play: (from?: number) => void;
  stop: () => void;
  tryAgain: (model?: string) => void;
  use: (text: string) => void;
  closeTry: () => void;
  star: () => void;
  remove: () => void;
};

type Props = {
  take: Take;
  /** The latest one leads the page, open; the rest are rows. */
  lead?: boolean;
  query?: string;
  /** The text in the editor, when it is open. */
  draft: string | null;
  saving: boolean;
  playing: Playing | null;
  second: Try | undefined;
  on: TakeActions;
};

export function TakeView({ take, lead = false, query = "", draft, saving, playing, second, on }: Props) {
  const [open, setOpen] = useState(false);
  const text = textOf(take);
  const has = text.trim() !== "";
  const happened = whatHappened(take);
  const running = isRunning(take);
  const went = running ? null : whereItWent(take);
  const count = words(text);
  const about = [take.app, mmss(take.audio_ms), lead && has && plural(count, "word"), take.fin != null && "fixed", take.saved && "starred"].filter(Boolean).join(", ");

  const what = happened && (
    <span className="what">
      <span className={happened.bad ? "alert" : undefined}>{happened.says}</span>
      {!has && !running && ` ${recordingNote(take)}`}
    </span>
  );
  const why = happened?.why && <p className="small soft">Reason: {happened.why}</p>;

  const quiet = (
    <>
      {has && take.has_audio && <Play playing={playing} on={on} total={take.audio_ms} />}
      {has && take.has_audio && (
        <Action disabled={second?.busy} onClick={() => on.tryAgain()}>
          {second?.busy ? "Writing it down again…" : "Try again"}
        </Action>
      )}
      <Action aria-pressed={take.saved} onClick={on.star}>
        {take.saved ? "Unstar" : "Star"}
      </Action>
      <Action onClick={on.remove}>Delete</Action>
    </>
  );
  const Retry = lead ? Button : Action;
  const again = !has && take.has_audio && (
    <>
      <Retry {...(lead ? { variant: "main" } : { strong: true })} data-do="retry" disabled={second?.busy} onClick={() => on.tryAgain()}>
        {second?.busy ? "Writing it down again…" : "Try again"}
      </Retry>
      <Play button={lead} playing={playing} on={on} total={take.audio_ms} />
    </>
  );

  const editor = draft !== null && <Editor draft={draft} saving={saving} on={on} />;
  const found = query && !open ? excerpt(text, query) : null;
  const folds = !lead && (found !== null ? found !== text.trim() : isLong(text));
  const said = found !== null ? (
    <p className="said">
      <Marked text={found} query={query} />
    </p>
  ) : folds && !open ? (
    <p className="said clamp">{text}</p>
  ) : (
    <Said take={take} lead={lead} query={query} playing={playing} on={on} />
  );
  const extra = second && !second.busy && <SecondTry take={take} second={second} on={on} />;

  if (lead)
    return (
      <article aria-label="Latest dictation" data-take={take.id} className="grid gap-4">
        <div>
          {what && (
            <p className="small soft" role="status">
              {what}
            </p>
          )}
          <p className="small soft">
            {dayLabel(take.created_at)} at {timeOfDay(take.created_at)}
            {take.app ? ", in " : ", "}
            {about}
          </p>
          {went && <p className="small soft">{went}.</p>}
          {why}
        </div>
        {editor || (has && said)}
        {!editor && (
          <div className="acts">
            {has && (
              <>
                <Button variant={happened && take.outcome !== "Delivered" && !second?.text ? "main" : undefined} onClick={() => on.copy(text)}>
                  Copy
                </Button>
                <Button data-do="fix" onClick={on.edit}>
                  Fix a word
                </Button>
              </>
            )}
            {again}
            {quiet}
          </div>
        )}
        {extra}
      </article>
    );
  return (
    <li className="row" data-take={take.id}>
      <time dateTime={take.created_at}>{timeOfDay(take.created_at)}</time>
      <div className="min-w-0">
        {editor || (has ? said : <p className="said">{what}</p>)}
        {!has && why}
        {!editor && (
          <div className="foot">
            <span className="small soft">
              {about}
              {has && happened && ". "}
              {has && what}
              {folds && (
                <Action strong className="fold" aria-expanded={open} onClick={() => setOpen(!open)}>
                  {open ? "Show less" : `Show all ${plural(count, "word")}`}
                </Action>
              )}
            </span>
            {!running && (
              <span className={has ? "acts" : "acts on"}>
                {has && (
                  <>
                    <Action onClick={() => on.copy(text)}>Copy</Action>
                    <Action data-do="fix" onClick={on.edit}>
                      Fix
                    </Action>
                  </>
                )}
                {again}
                {quiet}
                {went && <span className="small soft">{went}</span>}
              </span>
            )}
          </div>
        )}
        {extra}
      </div>
    </li>
  );
}

function Play({ button, playing, on, total }: { button?: boolean; playing: Playing | null; on: TakeActions; total: number }) {
  const Kind = button ? Button : Action;
  return (
    <>
      <Kind onClick={() => (playing ? on.stop() : on.play())}>{playing ? "Stop" : "Play"}</Kind>
      {playing && (
        <span className="small soft num">
          {mmss(playing.ms)} of {mmss(total)}
        </span>
      )}
    </>
  );
}

function Marked({ text, query }: { text: string; query: string }) {
  return marks(text, query).map((m, i) => (m.hit ? <mark key={i}>{m.text}</mark> : m.text));
}

/** The whole text. With pauses it is paragraphs, each with its time. */
function Said({ take, lead, query, playing, on }: Pick<Props, "take" | "lead" | "playing" | "on"> & { query: string }) {
  const parts = paragraphs(take);
  if (parts.length === 1) return <p className={!lead ? "said" : isLong(parts[0].text) ? "read" : "take-text"}>{query ? <Marked text={parts[0].text} query={query} /> : parts[0].text}</p>;
  const now = playing ? parts.findLastIndex((p) => p.at_ms <= playing.ms) : -1;
  return (
    <div className="paras">
      {parts.map((p, i) => (
        <div key={i} className="para" aria-current={i === now || undefined}>
          {take.has_audio ? (
            <Action className="num" aria-label={`Play from ${mmss(p.at_ms)}`} onClick={() => on.play(p.at_ms)}>
              {mmss(p.at_ms)}
            </Action>
          ) : (
            <span className="small soft num">{mmss(p.at_ms)}</span>
          )}
          <p className="read">{query ? <Marked text={p.text} query={query} /> : p.text}</p>
        </div>
      ))}
    </div>
  );
}

function Editor({ draft, saving, on }: { draft: string; saving: boolean; on: TakeActions }) {
  const empty = !draft.trim();
  return (
    <div className="grid gap-3">
      <TextArea
        autoFocus
        aria-label="Fix this dictation"
        className="read"
        value={draft}
        disabled={saving}
        rows={Math.min(14, Math.max(3, Math.ceil(draft.length / 76) + 1))}
        onFocus={(e) => e.target.setSelectionRange(e.target.value.length, e.target.value.length)}
        onChange={(e) => on.type(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") on.cancel();
          if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
          if (e.ctrlKey || e.metaKey || !draft.includes("\n")) {
            e.preventDefault();
            if (!empty) on.save();
          }
        }}
      />
      <div className="acts">
        <Button variant="main" disabled={saving || empty} onClick={on.save}>
          Save and copy
        </Button>
        <Button onClick={on.cancel}>Cancel</Button>
        <span className="small soft">{draft.includes("\n") ? "Ctrl+Enter saves." : "Enter saves."} Esc cancels.</span>
      </div>
    </div>
  );
}

/** What another try gave. Nothing is pasted, copied or changed until the user says so. */
function SecondTry({ take, second, on }: { take: Take; second: Try; on: TakeActions }) {
  const models = useLoad(() => commands.listModels());
  const ready = (models.data ?? []).filter((m) => m.status === "Ready" && m.spec.family !== "Vad" && m.spec.family !== "Diarization");
  const [model, setModel] = useState("");
  const text = textOf(take).trim();
  const other = second.text !== undefined && second.text.trim() !== text ? second.text.trim() : null;
  return (
    <section aria-label="Second try" className="note mt-2">
      {second.error !== undefined ? (
        <p role="alert" className="alert">
          {second.error}
        </p>
      ) : other === null ? (
        <p role="status">The second try says the same.</p>
      ) : (
        <>
          <p role="status" className="small soft">
            The second try says this. Nothing is pasted or changed yet.
          </p>
          <p className="read">
            {wordDiff(text, other).map((p, i) => (
              <span key={i}>
                {i > 0 && " "}
                {p.kind === "same" ? p.text : p.kind === "add" ? <ins>{p.text}</ins> : <del>{p.text}</del>}
              </span>
            ))}
          </p>
        </>
      )}
      <div className="acts">
        {other !== null && (
          <>
            <Button variant="main" onClick={() => on.copy(other)}>
              Copy
            </Button>
            <Button onClick={() => on.use(other)}>Use this text</Button>
          </>
        )}
        {ready.length > 1 && (
          <>
            <Select aria-label="Speech model for another try" value={model} onChange={(e) => setModel(e.target.value)}>
              <option value="">Another speech model</option>
              {ready.map((m) => (
                <option key={m.spec.id} value={m.spec.id}>
                  {m.spec.name}
                </option>
              ))}
            </Select>
            <Button disabled={!model} onClick={() => on.tryAgain(model)}>
              Try with it
            </Button>
          </>
        )}
        <Action onClick={on.closeTry}>Close</Action>
      </div>
    </section>
  );
}

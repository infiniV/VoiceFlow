import { useEffect, useRef, useState } from "react";
import { commands, events } from "@/lib/bindings";
import type { ModelRow_Serialize, ModelStatus } from "@/lib/bindings";
import { amount, bytes, eta, percent } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Button, Progress } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

/** Without news for this long, the connection is gone. The app itself gives up after a minute. */
const STILL_MS = 10_000;
/** From here on it is worth saying that the user can do something else. */
const SLOW_S = 10 * 60;

export type Download = {
  model: ModelRow_Serialize | undefined;
  /** How far it got, kept after a failure. */
  done: number;
  still: boolean;
  start: () => void;
};

/** The one download of setup: the chosen speech model, or the recommended one. It begins when `wanted`. */
export function useDownload(wanted: boolean): Download {
  const models = useLoad(() => commands.listModels());
  const model = models.data?.find((m) => m.selected) ?? models.data?.find((m) => m.spec.role === "Default");
  const [done, setDone] = useState(0);
  const [news, setNews] = useState(0);
  const [stillAt, setStillAt] = useState(-1);
  const asked = useRef(false);

  const { setData } = models;
  const setStatus = (id: string, status: ModelStatus) => setData((rows) => rows?.map((r) => (r.spec.id === id ? { ...r, status } : r)));
  useEvent(events.modelEvent, ({ id, status }) => {
    if (id !== model?.spec.id) return;
    setStatus(id, status);
    setNews((n) => n + 1);
    if (typeof status === "object" && status.Downloading) setDone(status.Downloading.done);
  });

  const start = () => {
    if (!model) return;
    const { id, bytes: total } = model.spec;
    setStatus(id, { Downloading: { done, total, bps: 0 } });
    setNews((n) => n + 1);
    // Choosing a model that is not on disk downloads it.
    const go = model.selected ? commands.downloadModel(id) : commands.selectModel(id);
    go.catch((e) => setStatus(id, { Failed: { error: errorMessage(e) } }));
  };

  const missing = model?.status === "Missing";
  useEffect(() => {
    if (!wanted || !missing || asked.current) return;
    asked.current = true;
    start();
  });

  const going = typeof model?.status === "object" && !!model.status.Downloading;
  useEffect(() => {
    if (!going) return;
    const timer = setTimeout(() => setStillAt(news), STILL_MS);
    return () => clearTimeout(timer);
  }, [going, news]);

  return { model, done, still: going && stillAt === news, start };
}

/** The words of vf-net. */
const isOffline = (error: string) => /stay offline/i.test(error);

function whyFailed(error: string, done: number, total: number): string {
  if (isOffline(error)) return "“Stay offline” is on, so the speech model can't be downloaded.";
  if (/no space|os error (28|112)\b/i.test(error)) return `There is no room for the speech model. Free ${bytes(total - done)}, then try again.`;
  if (/checksum/i.test(error)) return "The speech model arrived damaged. Try again to get a new copy.";
  return done > 0 ? `The download stopped at ${amount(done, total)}. Check your connection.` : "The download didn't start. Check your connection.";
}

/** Along the bottom of every step, until the speech model is here. */
export function DownloadBar({ download: { model, done, still, start }, goOnline }: { download: Download; goOnline: () => Promise<unknown> }) {
  if (!model || typeof model.status !== "object") return null;
  const { bytes: total } = model.spec;
  if (model.status.Failed) {
    return (
      <footer>
        <p role="alert" className="small alert">
          {whyFailed(model.status.Failed.error, done, total)}
        </p>
        {isOffline(model.status.Failed.error) ? (
          <Button onClick={() => void goOnline().then((ok) => ok && start())}>Turn it off and download</Button>
        ) : (
          <Button onClick={start}>Try again</Button>
        )}
      </footer>
    );
  }
  const { bps } = model.status.Downloading;
  const left = eta(done, total, bps);
  const slow = bps > 0 && (total - done) / bps >= SLOW_S;
  const says = still
    ? `The download stands still at ${amount(done, total)}. Waiting for the connection.`
    : slow
      ? `Slow connection: ${amount(done, total)}, ${left}. Carry on meanwhile.`
      : `Getting the speech model, ${amount(done, total)}${left && `, ${left}`}. Carry on meanwhile.`;
  return (
    <footer>
      <p className="small soft num">{says}</p>
      <Progress value={percent(done, total)} label="Speech model download" />
    </footer>
  );
}

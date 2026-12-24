import { Link } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { CheckRow_Serialize, CheckState, Fix, Session_Serialize } from "@/lib/bindings";
import { copyText, errorMessage } from "@/lib/platform";
import { engineLabel } from "@/lib/format";
import { Action, useToast } from "@/dashboard/components/ui";
import { Snippet } from "@/dashboard/components/Snippet";
import { useEvent, useLoad } from "@/dashboard/hooks";

const stateLabel: Record<CheckState, string> = { Ok: "ok", Degraded: "degraded", Missing: "missing" };

function sessionLabel(s: Session_Serialize): string {
  if (typeof s === "string") return s === "MacOs" ? "macOS" : s;
  if (s.Wayland) {
    const c = s.Wayland.compositor;
    return `Wayland · ${typeof c === "string" ? c : c.Other}`;
  }
  return `X11${s.X11?.wm ? ` · ${s.X11.wm}` : ""}`;
}

function useCopy() {
  const toast = useToast();
  return async (text: string) => {
    try {
      await copyText(text);
      toast.push("Copied");
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
}

export function SystemPage() {
  const report = useLoad(() => commands.getCapabilities());
  const paths = useLoad(() => commands.getPaths());
  const engine = useLoad(() => commands.engineInfo());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));
  const copy = useCopy();
  const data = report.data;
  const counts = data?.rows.reduce<Record<CheckState, number>>((acc, r) => ({ ...acc, [r.state]: acc[r.state] + 1 }), { Ok: 0, Degraded: 0, Missing: 0 });

  return (
    <>
      <p className="small">
        <Link to="/settings">Settings</Link>
      </p>
      <h1 className="mt-2 mb-2">This computer</h1>
      <p className="soft">What works on this desktop, how, and what to change when something doesn't.</p>
      {report.error && <p role="alert" className="alert mt-4">{report.error}</p>}
      {data && counts && (
        <>
          <ul className="rows mt-8">
            {data.rows.map((row) => (
              <CheckRowView key={row.capability} row={row} copy={copy} />
            ))}
          </ul>
          <section className="mt-10">
            <h2 className="mb-4">Details</h2>
            <dl className="grid grid-cols-2 gap-x-10 gap-y-4 sm:grid-cols-3">
              <Fact label="VoiceFlow" value="2.0.0" />
              <Fact label="System" value={data.caps.os === "MacOs" ? "macOS" : data.caps.os} />
              <Fact label="Session" value={sessionLabel(data.caps.session)} />
              <Fact label="Pill" value={data.caps.overlay} />
              <Fact label="Flatpak" value={data.caps.flatpak ? "yes" : "no"} />
              <Fact label="Tray" value={data.caps.tray ? "available" : "none"} />
              <Fact label="Computer sound" value={data.caps.loopback ? "available" : "none"} />
              <Fact label="Pastes with" value={data.caps.inject[0] ?? "clipboard only"} />
              <Fact label="Checks" value={`${counts.Ok} ok, ${counts.Degraded} degraded, ${counts.Missing} missing`} />
              <div className="col-span-full">
                <Fact label="Speech model" value={engineLabel(engine.data)} />
              </div>
            </dl>
          </section>
        </>
      )}
      {paths.data && (
        <section className="mt-10">
          <h2 className="mb-3">Where your data lives</h2>
          <ul className="rows">
            {Object.entries(paths.data).map(([key, value]) => (
              <li key={key}>
                <div className="min-w-0">
                  <p className="first-letter:uppercase">{key === "db" ? "database" : key.replace("_", " ")}</p>
                  <p className="small soft wrap-anywhere">{value}</p>
                </div>
                <Action aria-label={`Copy ${key} path`} onClick={() => void copy(value)}>
                  Copy
                </Action>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="small soft">{label}</dt>
      <dd className="wrap-anywhere">{value}</dd>
    </div>
  );
}

function CheckRowView({ row, copy }: { row: CheckRow_Serialize; copy: (t: string) => void }) {
  return (
    <li>
      <div className="min-w-0">
        <p className="first-letter:uppercase">{row.capability}</p>
        <p className="small soft">
          {row.why}
          {row.method && ` (${row.method})`}
        </p>
      </div>
      <span className={row.state === "Ok" ? "small soft" : "small alert"}>{stateLabel[row.state]}</span>
      {row.fix && (
        <div className="wide mt-3">
          <FixView fix={row.fix} copy={copy} />
        </div>
      )}
    </li>
  );
}

function FixView({ fix, copy }: { fix: Fix; copy: (t: string) => void }) {
  if (fix.Snippet || fix.Command) {
    const label = fix.Snippet?.label ?? fix.Command!.label;
    const text = fix.Snippet?.text ?? fix.Command!.cmd;
    return (
      <>
        <p className="small mb-2">
          {label}
          {fix.Command?.needs_root && <span className="soft"> (needs root)</span>}
        </p>
        <Snippet text={text} label={label} onCopy={copy} />
      </>
    );
  }
  if (fix.Link) {
    return (
      <a href={fix.Link.url} target="_blank" rel="noreferrer">
        {fix.Link.label}
      </a>
    );
  }
  if (fix.OpenSettings) {
    return (
      <Link to={`/settings#${fix.OpenSettings.pane}`} className="btn">
        {fix.OpenSettings.label}
      </Link>
    );
  }
  return null;
}

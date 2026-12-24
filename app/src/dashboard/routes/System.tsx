import { Copy, ExternalLink, Settings as SettingsIcon } from "lucide-react";
import { useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { CheckRow_Serialize, CheckState, Fix, Session_Serialize } from "@/lib/bindings";
import { copyText, errorMessage } from "@/lib/platform";
import { engineLabel } from "@/lib/format";
import { Badge, Button, IconButton, PageHeader, Panel, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const stateTone: Record<CheckState, "muted" | "warn" | "danger"> = { Ok: "muted", Degraded: "warn", Missing: "danger" };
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
    <div className="enter">
      <PageHeader
        title="System check"
        lead="What works on this desktop, how, and what to change when something does not."
      />
      {report.error && <p className="mb-4 text-sm text-danger">{report.error}</p>}
      {data && counts && (
        <>
          <div className="mb-8 grid grid-cols-2 gap-x-10 gap-y-5 md:grid-cols-4">
            <Fact label="OS" value={data.caps.os === "MacOs" ? "macOS" : data.caps.os} />
            <Fact label="Session" value={sessionLabel(data.caps.session)} />
            <Fact label="Overlay" value={data.caps.overlay} />
            <Fact label="Checks" value={`${counts.Ok} ok · ${counts.Degraded} degraded · ${counts.Missing} missing`} />
            <Fact label="Flatpak" value={data.caps.flatpak ? "yes" : "no"} />
            <Fact label="Tray" value={data.caps.tray ? "available" : "none"} />
            <Fact label="System audio" value={data.caps.loopback ? "available" : "none"} />
            <Fact label="Paste via" value={data.caps.inject[0] ?? "clipboard only"} />
            <div className="col-span-2 md:col-span-4">
              <Fact label="Speech model" value={engineLabel(engine.data)} />
            </div>
          </div>
          <Panel className="divide-y divide-line">
            {data.rows.map((row) => (
              <CheckRowView key={row.capability} row={row} copy={copy} />
            ))}
          </Panel>
        </>
      )}
      {paths.data && (
        <section className="mt-10">
          <h2 className="mb-3 text-sm font-medium">Where your data lives</h2>
          <Panel className="divide-y divide-line">
            {Object.entries(paths.data).map(([key, value]) => (
              <div key={key} className="flex items-center gap-4 px-5 py-2.5">
                <span className="w-24 shrink-0 text-xs text-muted first-letter:uppercase">{key === "db" ? "database" : key.replace("_", " ")}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-sm">{value}</span>
                <IconButton label={`Copy ${key} path`} onClick={() => copy(value)}>
                  <Copy size={14} />
                </IconButton>
              </div>
            ))}
          </Panel>
        </section>
      )}
    </div>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <p className="eyebrow mb-1.5">{label}</p>
      <p className="truncate text-sm">{value}</p>
    </div>
  );
}

function CheckRowView({ row, copy }: { row: CheckRow_Serialize; copy: (t: string) => void }) {
  return (
    <div className="px-5 py-4">
      <div className="flex flex-wrap items-center gap-3">
        <span className="font-medium">{row.capability}</span>
        {row.method && <span className="font-mono text-xs text-muted">{row.method}</span>}
        <span className="ml-auto">
          <Badge tone={stateTone[row.state]}>{stateLabel[row.state]}</Badge>
        </span>
      </div>
      <p className="mt-1.5 pl-5 text-sm text-muted">{row.why}</p>
      {row.fix && (
        <div className="mt-3 pl-5">
          <FixView fix={row.fix} copy={copy} />
        </div>
      )}
    </div>
  );
}

function FixView({ fix, copy }: { fix: Fix; copy: (t: string) => void }) {
  const navigate = useNavigate();
  if (fix.Snippet || fix.Command) {
    const label = fix.Snippet?.label ?? fix.Command!.label;
    const text = fix.Snippet?.text ?? fix.Command!.cmd;
    return (
      <div>
        <div className="mb-1.5 flex items-center gap-2 text-xs">
          <span className="font-medium">{label}</span>
          {fix.Command?.needs_root && <Badge tone="warn">needs root</Badge>}
        </div>
        <div className="flex items-start gap-2 rounded-md border border-line bg-secondary/60 p-3">
          <pre className="min-w-0 flex-1 overflow-x-auto font-mono text-xs leading-relaxed whitespace-pre-wrap">{text}</pre>
          <Button size="sm" variant="ghost" onClick={() => copy(text)} aria-label={`Copy: ${label}`}>
            <Copy size={13} />
            Copy
          </Button>
        </div>
      </div>
    );
  }
  if (fix.Link) {
    return (
      <a href={fix.Link.url} target="_blank" rel="noreferrer" className="inline-flex items-center gap-1.5 text-sm text-accent-ink hover:underline">
        {fix.Link.label}
        <ExternalLink size={13} />
      </a>
    );
  }
  if (fix.OpenSettings) {
    const pane = fix.OpenSettings.pane;
    return (
      <Button size="sm" onClick={() => navigate(`/settings#${pane}`)}>
        <SettingsIcon size={13} />
        {fix.OpenSettings.label}
      </Button>
    );
  }
  return null;
}

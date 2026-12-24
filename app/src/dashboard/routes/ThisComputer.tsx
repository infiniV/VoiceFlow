import type { ReactNode } from "react";
import { Link } from "react-router";
import { version } from "../../../package.json";
import { commands, events } from "@/lib/bindings";
import type { CapabilityReport_Serialize, EngineInfo, Fix, Session_Serialize } from "@/lib/bindings";
import { engineLabel } from "@/lib/format";
import { copyText, errorMessage } from "@/lib/platform";
import { Action, Button, useToast } from "@/dashboard/components/ui";
import { Snippet } from "@/dashboard/components/Snippet";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";

/** The names of the rows `report` in vf-platform sends. */
const TITLES: Record<string, string> = {
  hotkey: "Your key",
  paste: "Pasting",
  clipboard: "Copying",
  overlay: "The pill",
  tray: "Icon in the tray",
  loopback: "The other side of a call",
};

function desktopOf(s: Session_Serialize): string {
  if (typeof s === "string") return s === "MacOs" ? "macOS" : s;
  if (s.Wayland) return typeof s.Wayland.compositor === "string" ? s.Wayland.compositor : s.Wayland.compositor.Other || "Wayland";
  return s.X11?.wm ?? "X11";
}

/** For a bug report: what was found, and nothing the user said, named or stored. */
function details({ caps, rows }: CapabilityReport_Serialize, engine: EngineInfo | null | undefined): string {
  return [
    `VoiceFlow ${version}`,
    `${caps.os}${caps.flatpak ? ", Flatpak" : ""}, ${typeof caps.session === "string" ? caps.session : Object.keys(caps.session)[0]}, ${desktopOf(caps.session)}`,
    ...rows.map((r) => `${r.capability}: ${r.state}${r.method ? `, ${r.method}` : ""}`),
    `speech: ${engine ? `${engine.model.startsWith("custom:") ? "a model file" : engine.model}, ${engine.backend}` : "not loaded"}`,
  ].join("\n");
}

export function ThisComputerPage() {
  const toast = useToast();
  const { settings } = useSettings();
  const report = useLoad(() => commands.getCapabilities());
  const paths = useLoad(() => commands.getPaths());
  const engine = useLoad(() => commands.engineInfo());
  const devices = useLoad(() => commands.listDevices());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));

  const copy = async (text: string) => {
    try {
      await copyText(text);
      toast.push("Copied");
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const chosen = settings?.audio.input;
  const mic = devices.data && (chosen ? devices.data.find((d) => d.key === chosen) : (devices.data.find((d) => d.is_default) ?? devices.data[0]));
  const data = report.data;

  return (
    <>
      <p className="small">
        <Link to="/settings" state={{ rare: true }}>
          Settings
        </Link>
      </p>
      <h1 className="mt-2 mb-6">This computer</h1>
      {report.error && <p role="alert" className="alert mb-4">{report.error}</p>}
      {data && (
        <>
          <ul className="rows">
            {data.rows.map((r) => (
              <Check key={r.capability} id={r.capability} title={TITLES[r.capability] ?? r.capability} says={r.why} bad={r.state === "Missing" || (r.state === "Degraded" && r.fix !== null)}>
                {r.fix && <FixView fix={r.fix} copy={copy} />}
              </Check>
            ))}
            {settings && devices.data && (
              <Check
                id="microphone"
                title="Microphone"
                bad={!mic}
                says={mic ? `${mic.name}.` : chosen ? "The one you picked isn't connected. Connect it, or pick another in Settings." : "None found. Connect one, then open this page again."}
              />
            )}
            <Check id="speech" title="Speech model" says={engineLabel(engine.data)} />
            {paths.data && (
              <Check id="files" title="Your files" says={paths.data.data_dir}>
                <Action aria-label="Copy the path of your files" onClick={() => void copy(paths.data!.data_dir)}>
                  Copy the path
                </Action>
              </Check>
            )}
          </ul>
          <p className="small soft mt-6">
            VoiceFlow {version} on {desktopOf(data.caps.session)}
          </p>
          <div className="acts mt-3">
            <Button onClick={() => void copy(details(data, engine.data))}>Copy details for a bug report</Button>
            <span className="small soft">Nothing you said is in them.</span>
          </div>
        </>
      )}
    </>
  );
}

function Check({ id, title, says, bad = false, children }: { id: string; title: string; says: string; bad?: boolean; children?: ReactNode }) {
  return (
    <li data-check={id}>
      <div className="wide min-w-0">
        <p>{title}</p>
        <p className={bad ? "small alert wrap-anywhere" : "small soft wrap-anywhere"}>{says}</p>
        {children && <div className="mt-2">{children}</div>}
      </div>
    </li>
  );
}

function FixView({ fix, copy }: { fix: Fix; copy: (t: string) => Promise<void> }) {
  const text = fix.Snippet?.text ?? fix.Command?.cmd;
  if (text) {
    const label = (fix.Snippet ?? fix.Command)!.label;
    return (
      <>
        <p className="small mb-2">
          {label}
          {fix.Command?.needs_root && " It asks for your administrator password."}
        </p>
        <Snippet text={text} label={label} onCopy={(t) => void copy(t)} />
      </>
    );
  }
  if (fix.Link) {
    return (
      <a href={fix.Link.url} target="_blank" rel="noreferrer" className="small">
        {fix.Link.label}
      </a>
    );
  }
  // The app cannot open the system's own settings, so it says where to look.
  return <p className="small">{fix.OpenSettings?.label}</p>;
}

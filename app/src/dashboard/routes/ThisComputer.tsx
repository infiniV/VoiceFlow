import type { ReactNode } from "react";
import { Link } from "react-router";
import { version } from "../../../package.json";
import { commands, events } from "@/lib/bindings";
import type { CapabilityReport_Serialize, EngineInfo, Session_Serialize } from "@/lib/bindings";
import { engineLabel } from "@/lib/format";
import { Fix } from "@/dashboard/components/Fix";
import { useCopy } from "@/dashboard/components/Snippet";
import { Action, Button } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { micInUse } from "@/dashboard/routes/settings/Microphone";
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
  if (typeof s === "string") return s === "MacOs" ? "macOS (beta)" : s;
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
  const { settings } = useSettings();
  const report = useLoad(() => commands.getCapabilities());
  const paths = useLoad(() => commands.getPaths());
  const engine = useLoad(() => commands.engineInfo());
  const devices = useLoad(() => commands.listDevices());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));
  // Also sent when the model moves to another processor.
  useEvent(events.modelEvent, () => void engine.reload());

  const copy = useCopy();

  const chosen = settings?.audio.input;
  const mic = settings && devices.data && micInUse(settings, devices.data);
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
                {r.fix && <Fix fix={r.fix} />}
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

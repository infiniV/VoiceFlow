import { Link } from "react-router";
import { useSettings } from "@/dashboard/settings";

/** Is “Stay offline” on? Then no request leaves VoiceFlow, and buttons that need one say so instead. */
export function useOffline(): boolean {
  return useSettings().settings?.general.offline ?? false;
}

/** Why a button does nothing now, right where it is. `what` ends the sentence. */
export function OfflineNote({ id, what }: { id?: string; what: string }) {
  return (
    <p id={id} role="status" className="small soft">
      “Stay offline” is on, so {what}. You can turn it off in <Link to="/settings">Settings</Link>.
    </p>
  );
}

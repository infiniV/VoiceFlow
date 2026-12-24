import { useState } from "react";
import { commands } from "@/lib/bindings";
import { plural } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { useLoad } from "@/dashboard/hooks";

/** The history of the older VoiceFlow, while it is there and not copied. Nothing is copied before `copy` is called. */
export function useV1() {
  const { data, setData } = useLoad(() => commands.v1Waiting());
  const [copying, setCopying] = useState(false);
  const copy = async (): Promise<{ ok: boolean; says: string }> => {
    setCopying(true);
    let got;
    try {
      const { dictations, meetings } = await commands.importV1();
      setData(false);
      got = { ok: true, says: `Copied ${plural(dictations, "dictation")} and ${plural(meetings, "meeting")}.` };
    } catch (e) {
      got = { ok: false, says: `Nothing was copied: ${errorMessage(e)}` };
    }
    setCopying(false);
    return got;
  };
  return { waiting: data === true, copying, copy };
}

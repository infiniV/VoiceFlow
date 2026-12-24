import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { commands } from "@/lib/bindings";
import type { Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { deepMerge } from "@/lib/merge";
import type { Theme } from "@/lib/aurora";
import { useToast } from "@/dashboard/components/ui";

/** `save` takes only what changes. */
type Ctx = { settings: Settings_Serialize | null; theme: Theme; save: (next: Settings_Deserialize) => Promise<Settings_Serialize | null> };

const SettingsContext = createContext<Ctx>({ settings: null, theme: "light", save: async () => null });

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
const watchSystem = (changed: () => void) => {
  darkQuery.addEventListener("change", changed);
  return () => darkQuery.removeEventListener("change", changed);
};

export function useSettings(): Ctx {
  return useContext(SettingsContext);
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings_Serialize | null>(null);
  const toast = useToast();
  useEffect(() => {
    commands.getSettings().then(setSettings, (e) => toast.push(`Your settings couldn't be opened: ${errorMessage(e)}`, { tone: "error" }));
  }, [toast]);
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const save = useCallback(
    (patch: Settings_Deserialize) => {
      const run = async () => {
        try {
          // The backend takes the whole document and changes it too (picking a speech model does), so the patch goes on
          // what it has now, and one save waits for the one before it.
          const saved = await commands.setSettings(deepMerge(await commands.getSettings(), patch));
          setSettings(saved);
          return saved;
        } catch (e) {
          toast.push(`Not saved: ${errorMessage(e)}`, { tone: "error" });
          return null;
        }
      };
      const done = last.current.then(run);
      last.current = done;
      return done;
    },
    [toast],
  );
  const systemDark = useSyncExternalStore(watchSystem, () => darkQuery.matches);
  const chosen = settings?.ui.theme ?? "System";
  const theme: Theme = chosen === "Dark" || (chosen === "System" && systemDark) ? "dark" : "light";
  const calm = settings?.ui.reduced_motion ?? false;
  useLayoutEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
    document.documentElement.classList.toggle("reduced-motion", calm);
  }, [theme, calm]);
  return <SettingsContext.Provider value={{ settings, theme, save }}>{children}</SettingsContext.Provider>;
}

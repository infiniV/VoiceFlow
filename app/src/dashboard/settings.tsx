import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { commands } from "@/lib/bindings";
import type { Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { deepMerge } from "@/lib/merge";
import type { Theme } from "@/lib/aurora";
import { useToast } from "@/dashboard/components/ui";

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
  const current = useRef<Settings_Serialize | null>(null);
  const apply = useCallback((s: Settings_Serialize) => {
    current.current = s;
    setSettings(s);
  }, []);
  useEffect(() => {
    commands.getSettings().then(apply, (e) => toast.push(`Could not load settings: ${errorMessage(e)}`, { tone: "error" }));
  }, [toast, apply]);
  const save = useCallback(
    async (patch: Settings_Deserialize) => {
      const base = current.current;
      if (!base) return null;
      try {
        const saved = await commands.setSettings(deepMerge(base, patch));
        apply(saved);
        return saved;
      } catch (e) {
        toast.push(`Not saved: ${errorMessage(e)}`, { tone: "error" });
        return null;
      }
    },
    [toast, apply],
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

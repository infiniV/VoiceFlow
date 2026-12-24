import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { commands } from "@/lib/bindings";
import type { Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { deepMerge } from "@/lib/merge";
import { useToast } from "@/dashboard/components/ui";

type Ctx = { settings: Settings_Serialize | null; save: (next: Settings_Deserialize) => Promise<Settings_Serialize | null> };

const SettingsContext = createContext<Ctx>({ settings: null, save: async () => null });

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
  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    const media = window.matchMedia?.("(prefers-color-scheme: dark)");
    const applyTheme = () => {
      const dark = settings.ui.theme === "Dark" || (settings.ui.theme === "System" && (media?.matches ?? true));
      root.classList.toggle("dark", dark);
      root.classList.toggle("reduced-motion", settings.ui.reduced_motion);
    };
    applyTheme();
    media?.addEventListener?.("change", applyTheme);
    return () => media?.removeEventListener?.("change", applyTheme);
  }, [settings]);
  return <SettingsContext.Provider value={{ settings, save }}>{children}</SettingsContext.Provider>;
}

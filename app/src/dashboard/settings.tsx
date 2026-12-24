import { createContext, useCallback, useContext, useEffect, useState } from "react";
import type { ReactNode } from "react";
import { commands } from "@/lib/bindings";
import type { Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { useToast } from "@/dashboard/components/ui";

type Ctx = { settings: Settings_Serialize | null; save: (next: Settings_Deserialize) => Promise<Settings_Serialize | null> };

const SettingsContext = createContext<Ctx>({ settings: null, save: async () => null });

export function useSettings(): Ctx {
  return useContext(SettingsContext);
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings_Serialize | null>(null);
  const toast = useToast();
  useEffect(() => {
    commands.getSettings().then(setSettings, (e) => toast.push(`Could not load settings: ${errorMessage(e)}`, { tone: "error" }));
  }, [toast]);
  const save = useCallback(
    async (next: Settings_Deserialize) => {
      try {
        const saved = await commands.setSettings(next);
        setSettings(saved);
        return saved;
      } catch (e) {
        toast.push(`Not saved: ${errorMessage(e)}`, { tone: "error" });
        return null;
      }
    },
    [toast],
  );
  useEffect(() => {
    if (!settings) return;
    const root = document.documentElement;
    const media = window.matchMedia?.("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = settings.ui.theme === "Dark" || (settings.ui.theme === "System" && (media?.matches ?? true));
      root.classList.toggle("dark", dark);
      root.classList.toggle("reduced-motion", settings.ui.reduced_motion);
    };
    apply();
    media?.addEventListener?.("change", apply);
    return () => media?.removeEventListener?.("change", apply);
  }, [settings]);
  return <SettingsContext.Provider value={{ settings, save }}>{children}</SettingsContext.Provider>;
}

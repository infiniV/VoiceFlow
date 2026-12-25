import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { mockCommands } from "@/lib/bindings";
import { setPicker, setSaver } from "@/lib/platform";
import { desktopFixture, histories } from "@/mock/fixtures";
import { createMockHandlers } from "@/mock/handlers";
import type { MockOptions } from "@/mock/handlers";

export function installMocks(): void {
  const params = new URLSearchParams(location.search);
  const history = histories[params.get("history") as keyof typeof histories]?.();
  const on = (name: string) => !params.has(name);
  // `?fresh` opens setup. `&nomodel&nomic&desktop=copy` are first runs with something missing, `&still` stops the clock.
  const meeting = params.get("meeting") as MockOptions["meeting"];
  const handlers = createMockHandlers({
    live: on("still"),
    onboarded: on("fresh"),
    modelReady: on("nomodel"),
    empty: params.has("empty"),
    words: params.has("asked") ? "asked" : undefined,
    meeting,
    history,
    v1: params.has("v1"),
    crashed: params.has("crashed"),
  });
  const desktop = params.get("desktop") as Parameters<typeof desktopFixture>[0] | null;
  if (desktop) handlers.getCapabilities = () => desktopFixture(desktop);
  if (params.has("nomic")) handlers.listDevices = () => [];
  mockCommands(handlers);
  mockConvertFileSrc("linux");
  setPicker(async ({ extensions }) => `/home/user/Downloads/sample.${extensions[0]}`);
  setSaver(async ({ name }) => `/home/user/Documents/${name}`);
}

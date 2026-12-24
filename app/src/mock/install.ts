import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { mockCommands } from "@/lib/bindings";
import { setPicker } from "@/lib/platform";
import { histories } from "@/mock/fixtures";
import { createMockHandlers } from "@/mock/handlers";
import type { MockOptions } from "@/mock/handlers";

export function installMocks(): void {
  const params = new URLSearchParams(location.search);
  const history = histories[params.get("history") as keyof typeof histories]?.();
  const meeting = params.get("meeting") as MockOptions["meeting"];
  mockCommands(createMockHandlers({ live: true, onboarded: !params.has("fresh"), empty: params.has("empty"), words: params.has("asked") ? "asked" : undefined, meeting, history }));
  mockConvertFileSrc("linux");
  setPicker(async ({ extensions }) => `/home/user/Downloads/sample.${extensions[0]}`);
}

import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { mockCommands } from "@/lib/bindings";
import { setPicker } from "@/lib/platform";
import { histories } from "@/mock/fixtures";
import { createMockHandlers } from "@/mock/handlers";

export function installMocks(): void {
  const params = new URLSearchParams(location.search);
  const history = histories[params.get("history") as keyof typeof histories]?.();
  mockCommands(createMockHandlers({ live: true, onboarded: !params.has("fresh"), history }));
  mockConvertFileSrc("linux");
  setPicker(async ({ extensions }) => `/home/user/Downloads/sample.${extensions[0]}`);
}

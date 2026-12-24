import { mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { mockCommands } from "@/lib/bindings";
import { setPicker } from "@/lib/platform";
import { createMockHandlers } from "@/mock/handlers";

export function installMocks(): void {
  const params = new URLSearchParams(location.search);
  mockCommands(createMockHandlers({ live: true, onboarded: !params.has("fresh") }));
  mockConvertFileSrc("linux");
  setPicker(async ({ extensions }) => `/home/user/Downloads/sample.${extensions[0]}`);
}

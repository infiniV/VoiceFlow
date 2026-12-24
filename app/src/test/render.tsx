import { render } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { mockCommands } from "@/lib/bindings";
import type { MockCommandHandlers } from "@/lib/bindings";
import { AppRoutes, Providers } from "@/dashboard/App";
import { createMockHandlers } from "@/mock/handlers";
import type { MockOptions } from "@/mock/handlers";

export function renderRoute(path: string, opts: MockOptions & { override?: Partial<MockCommandHandlers> } = {}) {
  const handle = mockCommands({ ...createMockHandlers(opts), ...opts.override });
  const view = render(
    <Providers>
      <MemoryRouter initialEntries={[path]}>
        <AppRoutes />
      </MemoryRouter>
    </Providers>,
  );
  return { ...view, calls: handle.calls };
}

export function callsOf(calls: readonly { command: string; args: unknown }[], command: string) {
  return calls.filter((c) => c.command === command);
}

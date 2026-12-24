import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";
import { settingsFixture } from "@/mock/fixtures";
import { newPromptId, withPrompts } from "@/dashboard/components/PromptsEditor";

type Saved = ReturnType<typeof settingsFixture>;

async function open() {
  const view = renderRoute("/settings");
  await screen.findByRole("heading", { name: "AI cleanup" });
  const row = (path: string) => view.container.querySelector(`[data-field="${path}"]`) as HTMLElement;
  const lastSaved = () => {
    const sets = callsOf(view.calls, "setSettings");
    return (sets[sets.length - 1].args as { settings: Saved }).settings;
  };
  return { ...view, row, lastSaved };
}

describe("PromptsEditor", () => {
  it("adds a prompt", async () => {
    const { row, calls, lastSaved } = await open();
    fireEvent.click(within(row("text.cleanup.prompts")).getByRole("button", { name: /Add prompt/ }));
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    const prompts = lastSaved().text.cleanup.prompts;
    expect(prompts.map((p) => p.id)).toEqual(["email", "prompt-2"]);
    expect(prompts[1].template).toContain("${output}");
  });

  it("renames a prompt", async () => {
    const { row, calls, lastSaved } = await open();
    const name = within(row("text.cleanup.prompts")).getByLabelText("Prompt name");
    fireEvent.change(name, { target: { value: "Work email" } });
    fireEvent.blur(name);
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    expect(lastSaved().text.cleanup.prompts[0]).toMatchObject({ id: "email", name: "Work email" });
  });

  it("selects a default prompt, then deleting it clears the selection", async () => {
    const { row, calls, lastSaved } = await open();
    const select = within(row("text.cleanup.prompt")).getByRole("combobox", { name: "Default prompt" });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["Built-in", "Email"]);
    fireEvent.change(select, { target: { value: "email" } });
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    expect(lastSaved().text.cleanup.prompt).toBe("email");

    await waitFor(() => expect((select as HTMLSelectElement).value).toBe("email"));
    fireEvent.click(within(row("text.cleanup.prompts")).getByRole("button", { name: "Delete Email" }));
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(2));
    expect(lastSaved().text.cleanup.prompts).toEqual([]);
    expect(lastSaved().text.cleanup.prompt).toBeNull();
  });

  it("lists prompts in the per-app dropdown", async () => {
    const { row, calls, lastSaved } = await open();
    fireEvent.click(within(row("output.per_app")).getByRole("button", { name: /Add app/ }));
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    const select = await within(row("output.per_app")).findByRole("combobox", { name: "Prompt" });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["Default prompt", "Email"]);
    fireEvent.change(select, { target: { value: "email" } });
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(2));
    expect(lastSaved().output.per_app[0].prompt).toBe("email");
  });

  it("drops dangling per-app prompts and picks unused ids", () => {
    const s = settingsFixture();
    s.output.per_app = [{ app: "slack", chord: null, cleanup: null, style: null, prompt: "email" }];
    s.text.cleanup.prompt = "email";
    const next = withPrompts(s, []);
    expect(next.output.per_app[0].prompt).toBeNull();
    expect(next.text.cleanup.prompt).toBeNull();
    expect(newPromptId([{ id: "prompt-2", name: "a", template: "t" }])).toBe("prompt-3");
  });
});

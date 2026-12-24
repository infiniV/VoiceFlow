import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { callsOf, renderRoute } from "@/test/render";

const asks = () => within(screen.getByRole("region", { name: "Is this right?" }));
const words = () => within(screen.getByRole("region", { name: "Your words" }));
const terms = () => words().getAllByRole("listitem").map((li) => li.querySelector("p")!.textContent);

describe("Words", () => {
  it("asks first, then lists the words in use, and nothing that waits or was turned down", async () => {
    renderRoute("/words");
    expect(await screen.findByText("PipeWire")).toBeInTheDocument();
    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings).toEqual(["Is this right?", "Your words"]);
    expect(terms()).toEqual(["Hyprland", "PipeWire", "sig", "Tauri", "VoiceFlow"]);
    expect(asks().getByText("Parakeet")).toBeInTheDocument();
    expect(asks().getByText("You changed “para keet” to this.")).toBeInTheDocument();
    expect(screen.queryByText("gonna")).not.toBeInTheDocument();
    expect(screen.queryByRole("tab")).not.toBeInTheDocument();
  });

  it("uses a learned word only after a yes", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    expect(words().queryByText("Parakeet")).not.toBeInTheDocument();
    fireEvent.click(asks().getByRole("button", { name: "Yes, use Parakeet" }));
    await screen.findByText("From now on “para keet” becomes “Parakeet”.");
    expect(callsOf(calls, "suggestionAnswer").at(-1)?.args).toEqual({ id: 52, yes: true });
    expect(await words().findByText("Parakeet")).toBeInTheDocument();
    // The keyboard goes on to the next question.
    await waitFor(() => expect(screen.getByRole("button", { name: "Yes, use tauri-specta" })).toHaveFocus());
  });

  it("does not use a word after a no, and stops asking", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    fireEvent.click(asks().getByRole("button", { name: "No, not tauri-specta" }));
    await screen.findByText("“tauri specta” stays as it is.");
    expect(callsOf(calls, "suggestionAnswer").at(-1)?.args).toEqual({ id: 51, yes: false });
    fireEvent.click(asks().getByRole("button", { name: "No, not Parakeet" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Is this right?" })).not.toBeInTheDocument());
    expect(terms()).not.toContain("tauri-specta");
    await waitFor(() => expect(screen.getByRole("searchbox", { name: "Find a word" })).toHaveFocus());
  });

  it("adds a word with the keyboard, and is ready for the next one", async () => {
    const user = userEvent.setup();
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    await user.type(screen.getByLabelText("Write it like this"), "Kubernetes");
    await user.type(screen.getByLabelText("When I say (optional)"), "cooper net ease, cuber netties{Enter}");
    expect(await words().findByText("Kubernetes")).toBeInTheDocument();
    expect(words().getByText("when it hears “cooper net ease”, “cuber netties”")).toBeInTheDocument();
    expect(callsOf(calls, "dictionaryUpsert")[0].args).toMatchObject({ entry: { id: 0, heard_as: ["cooper net ease", "cuber netties"], status: "Active" } });
    expect(screen.getByLabelText("Write it like this")).toHaveFocus();
    expect(screen.getByLabelText("Write it like this")).toHaveValue("");
  });

  it("adds what you say to a word that is already there", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    fireEvent.change(screen.getByLabelText("Write it like this"), { target: { value: "PipeWire" } });
    fireEvent.change(screen.getByLabelText("When I say (optional)"), { target: { value: "pipe wire, pie pire" } });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await words().findByText("when it hears “pipe wire”, “pie pire”");
    expect(callsOf(calls, "dictionaryUpsert")[0].args).toMatchObject({ entry: { id: 2, heard_as: ["pipe wire", "pie pire"] } });
    expect(terms().filter((t) => t === "PipeWire")).toHaveLength(1);
  });

  it("shows an old snippet as a word and has no way to make a new one", async () => {
    renderRoute("/words");
    expect(await screen.findByText("say it to get “Best, / [Your name]”")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("removes a word and can undo it", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    fireEvent.click(screen.getByRole("button", { name: "Remove PipeWire" }));
    await waitFor(() => expect(terms()).not.toContain("PipeWire"));
    expect(callsOf(calls, "dictionaryDelete").at(-1)?.args).toEqual({ id: 2 });
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(terms()).toContain("PipeWire"));
  });

  it("a removed learned word is refused, so it is not suggested again", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    fireEvent.click(screen.getByRole("button", { name: "Remove Hyprland" }));
    await waitFor(() => expect(terms()).not.toContain("Hyprland"));
    expect(callsOf(calls, "dictionarySetStatus").at(-1)?.args).toEqual({ id: 4, status: "Rejected" });
    expect(callsOf(calls, "dictionaryDelete")).toHaveLength(0);
  });

  it("finds a word by how it is written or heard", async () => {
    renderRoute("/words");
    await screen.findByText("PipeWire");
    const find = screen.getByRole("searchbox", { name: "Find a word" });
    fireEvent.change(find, { target: { value: "tarry" } });
    expect(terms()).toEqual(["Tauri"]);
    fireEvent.change(find, { target: { value: "zeppelin" } });
    expect(words().getByText("No word matches “zeppelin”.")).toBeInTheDocument();
  });

  it("has one switch for file names from the project, off until it is pressed", async () => {
    const { calls } = renderRoute("/words", { empty: true });
    const names = await screen.findByRole("switch", { name: "File names from your project" });
    expect(names).not.toBeChecked();
    expect(screen.getAllByRole("switch")).toHaveLength(1);
    fireEvent.click(names);
    await waitFor(() => expect(names).toBeChecked());
    expect(callsOf(calls, "setSettings").at(-1)?.args).toMatchObject({ settings: { text: { file_names: true, fillers: true } } });
  });

  it("says what the page is for when it is empty", async () => {
    renderRoute("/words", { empty: true });
    expect(await screen.findByText("No words yet.")).toBeInTheDocument();
    expect(screen.getByText(/asks here before it uses anything/)).toBeInTheDocument();
    expect(screen.queryByRole("heading", { level: 2 })).not.toBeInTheDocument();
  });
});

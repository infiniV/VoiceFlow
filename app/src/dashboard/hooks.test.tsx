import { useLayoutEffect, useState } from "react";
import { act, render, renderHook, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { useFocusNext } from "./hooks";

/** Asks for a row right after a render and moves that row in the same step, as deleting the latest take does. */
function MovesTheRowItAsksFor() {
  const focusNext = useFocusNext();
  const [moved, setMoved] = useState(false);
  useLayoutEffect(() => {
    if (moved) return;
    focusNext("[data-row]");
    // eslint-disable-next-line react-hooks/set-state-in-effect -- the test needs a step before this render's effects run
    setMoved(true);
  }, [moved, focusNext]);
  const row = <button data-row>row</button>;
  return moved ? <article>{row}</article> : <ul>{row}</ul>;
}

it("focuses the row where the next render puts it, not where it was", () => {
  render(<MovesTheRowItAsksFor />);
  expect(screen.getByRole("article")).toContainElement(document.activeElement as HTMLElement);
});

it("waits for a row that is not drawn yet", () => {
  const { result, rerender } = renderHook(useFocusNext);
  act(() => result.current("[data-late]"));
  expect(document.body).toHaveFocus();
  const late = document.body.appendChild(document.createElement("button"));
  late.dataset.late = "";
  rerender();
  expect(late).toHaveFocus();
  late.remove();
});

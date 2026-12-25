import { expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { ChordInput } from "@/dashboard/components/ChordInput";

it("survives the release of the Enter that opened it, then takes the next keys", () => {
  const onChange = vi.fn();
  render(<ChordInput label="Talk" value={[{ F: 9 }]} onChange={onChange} />);
  fireEvent.click(screen.getByRole("button", { name: /^Talk: F9/ }));
  fireEvent.keyUp(window, { key: "Enter" });
  expect(screen.getByText("Press the keys…")).toBeInTheDocument();
  fireEvent.keyDown(window, { key: "F8" });
  fireEvent.keyUp(window, { key: "F8" });
  expect(onChange).toHaveBeenCalledWith([{ F: 8 }]);
});

import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Modal } from "./Modal";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("Modal", () => {
  it("shows the title of an alert, and names a panel or a window without showing it", () => {
    const { rerender } = render(
      <Modal title="Quit termx?" testId="dialog" onClose={vi.fn()}>
        <button type="button">Quit</button>
      </Modal>,
    );
    expect(screen.getByRole("heading", { name: "Quit termx?" })).toBeInTheDocument();
    expect(screen.getByTestId("dialog")).toHaveClass("modal-alert");

    for (const variant of ["panel", "window"] as const) {
      rerender(
        <Modal title="Command palette" testId="dialog" onClose={vi.fn()} variant={variant}>
          <input aria-label="Search" />
        </Modal>,
      );
      expect(screen.queryByRole("heading")).toBeNull();
      expect(screen.getByRole("dialog")).toHaveAccessibleName("Command palette");
      expect(screen.getByTestId("dialog")).toHaveClass(`modal-${variant}`);
    }
  });

  it("springs in from a little smaller, and fades in", () => {
    const animate = vi.fn();
    vi.spyOn(HTMLElement.prototype, "animate").mockImplementation(animate);
    render(
      <Modal title="Settings" testId="dialog" onClose={vi.fn()} variant="window">
        <button type="button">OK</button>
      </Modal>,
    );
    expect(animate).toHaveBeenCalled();
    const [keyframes] = animate.mock.calls[0] as [Keyframe[]];
    expect(keyframes[0]).toMatchObject({ opacity: 0, transform: "scale(0.9600)" });
    expect(keyframes.at(-1)).toMatchObject({ opacity: 1, transform: "scale(1.0000)" });
  });

  it("closes with Escape and a press outside, and gives the focus back", () => {
    const before = document.createElement("button");
    document.body.append(before);
    before.focus();
    const onClose = vi.fn();
    const { unmount } = render(
      <Modal title="Close?" testId="dialog" onClose={onClose}>
        <button type="button" data-autofocus>
          Close
        </button>
      </Modal>,
    );
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    fireEvent.keyDown(screen.getByTestId("dialog"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
    const backdrop = screen.getByTestId("dialog").parentElement;
    if (!backdrop) throw new Error("no backdrop");
    fireEvent.mouseDown(backdrop);
    expect(onClose).toHaveBeenCalledTimes(2);
    unmount();
    expect(before).toHaveFocus();
    before.remove();
  });
});

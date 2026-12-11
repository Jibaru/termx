import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { Menu, type MenuItem } from "./Menu";

const item = (label: string, disabled = false): MenuItem => ({
  label,
  disabled,
  onSelect: vi.fn(),
});

function renderMenu(items: MenuItem[]) {
  const onClose = vi.fn();
  render(<Menu label="Things" items={items} at={{ x: 0, y: 0 }} onClose={onClose} />);
  return { menu: screen.getByRole("menu", { name: "Things" }), onClose };
}

describe("Menu", () => {
  it("does not focus a disabled item when it opens, and the arrows skip it", () => {
    const { menu } = renderMenu([
      item("One", true),
      item("Two"),
      item("Three", true),
      item("Four"),
    ]);
    const two = screen.getByRole("menuitem", { name: "Two" });
    const four = screen.getByRole("menuitem", { name: "Four" });

    expect(screen.getByRole("menuitem", { name: "One" })).toBeDisabled();
    expect(document.activeElement).toBe(two);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(four);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(two);
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(four);
  });

  it("does nothing on a disabled item", () => {
    const disabled = item("One", true);
    const { onClose } = renderMenu([disabled, item("Two")]);

    fireEvent.click(screen.getByRole("menuitem", { name: "One" }));

    expect(disabled.onSelect).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("focuses itself when every item is disabled, so Escape and Tab still close it", () => {
    const { menu, onClose } = renderMenu([item("One", true), item("Two", true)]);

    expect(document.activeElement).toBe(menu);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(menu);
    fireEvent.keyDown(menu, { key: "Escape" });
    expect(onClose).toHaveBeenLastCalledWith("escape");
    fireEvent.keyDown(menu, { key: "Tab" });
    expect(onClose).toHaveBeenLastCalledWith("tab");
  });

  it("says why it closes", () => {
    const two = item("Two");
    const { onClose } = renderMenu([item("One"), two]);

    fireEvent.click(screen.getByRole("menuitem", { name: "Two" }));
    expect(onClose).toHaveBeenLastCalledWith("select");
    expect(two.onSelect).toHaveBeenCalledOnce();

    fireEvent.pointerDown(document.body);
    expect(onClose).toHaveBeenLastCalledWith("outside");
  });

  it("goes to the first and the last item with Home and End", () => {
    const { menu } = renderMenu([item("One"), item("Two"), item("Three", true)]);
    fireEvent.keyDown(menu, { key: "End" });
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Two" }));
    fireEvent.keyDown(menu, { key: "Home" });
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "One" }));
  });

  it("highlights the item under the pointer, as the keyboard does", () => {
    renderMenu([item("One"), item("Two")]);
    const two = screen.getByRole("menuitem", { name: "Two" });
    fireEvent.pointerMove(two);
    expect(document.activeElement).toBe(two);
  });

  it("draws separators where asked, and before the first destructive item", () => {
    const { menu } = renderMenu([
      item("One"),
      { ...item("Two"), separator: true },
      item("Three"),
      { ...item("Close"), danger: true },
      { ...item("Delete"), danger: true },
    ]);
    const order = [...menu.children].map((child) =>
      child.getAttribute("role") === "separator" ? "|" : child.textContent,
    );
    expect(order).toEqual(["One", "|", "Two", "Three", "|", "Close", "Delete"]);
  });
});

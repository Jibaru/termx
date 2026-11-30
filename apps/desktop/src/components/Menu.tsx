import { type KeyboardEvent, type RefObject, useEffect, useRef } from "react";

export interface MenuItem {
  label: string;
  /** The shortcut, written for the user. */
  shortcut?: string | null;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
  testId?: string;
}

interface MenuProps {
  label: string;
  items: MenuItem[];
  /**
   * Where the menu opens, in window coordinates: its top left corner, or
   * its bottom left corner when it opens `above` that point.
   */
  at: { x: number; y: number };
  placement?: "below" | "above";
  /** The button that opened it: a press there is left to that button. */
  anchor?: RefObject<HTMLElement | null>;
  testId?: string;
  /**
   * Closes it, saying why: the focus goes back to where it was only after
   * Escape, Tab or a choice, not after a press elsewhere.
   */
  onClose: (reason: MenuCloseReason) => void;
}

export type MenuCloseReason = "escape" | "tab" | "select" | "outside";

/**
 * A small context menu: opens with its first item focused, moves with the
 * arrow keys, closes with Escape, a click elsewhere or a choice.
 */
export function Menu({
  label,
  items,
  at,
  placement = "below",
  anchor,
  testId = "context-menu",
  onClose,
}: MenuProps) {
  const menu = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);

  useEffect(() => {
    close.current = onClose;
  });

  useEffect(() => {
    // With every item disabled, the menu itself takes the focus, so that
    // Escape and Tab still close it.
    const first = menu.current?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)');
    (first ?? menu.current)?.focus();
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node;
      if (menu.current?.contains(target) || anchor?.current?.contains(target)) return;
      close.current("outside");
    };
    window.addEventListener("pointerdown", onPointer, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
    };
  }, [anchor]);

  const move = (event: KeyboardEvent, step: number) => {
    event.preventDefault();
    const entries = [
      ...(menu.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? []),
    ];
    const index = entries.indexOf(document.activeElement as HTMLElement);
    entries[(index + step + entries.length) % entries.length]?.focus();
  };

  return (
    <div
      ref={menu}
      role="menu"
      aria-label={label}
      className="menu"
      tabIndex={-1}
      data-testid={testId}
      style={
        placement === "above"
          ? { left: at.x, bottom: window.innerHeight - at.y }
          : { left: at.x, top: at.y }
      }
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === "ArrowDown") move(event, 1);
        else if (event.key === "ArrowUp") move(event, -1);
        else if (event.key === "Escape" || event.key === "Tab") {
          event.preventDefault();
          onClose(event.key === "Escape" ? "escape" : "tab");
        }
      }}
    >
      {items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          tabIndex={-1}
          className="menu-item"
          data-danger={item.danger ? true : undefined}
          data-testid={item.testId}
          disabled={item.disabled}
          onClick={() => {
            onClose("select");
            item.onSelect();
          }}
        >
          <span>{item.label}</span>
          {item.shortcut && <kbd className="menu-shortcut">{item.shortcut}</kbd>}
        </button>
      ))}
    </div>
  );
}

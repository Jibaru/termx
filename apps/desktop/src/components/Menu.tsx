import {
  Fragment,
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
} from "react";

import { springIn } from "../theme/motion";

export interface MenuItem {
  label: string;
  /** The shortcut, written for the user. */
  shortcut?: string | null;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
  testId?: string;
  /** A separator above it, between two groups of items. */
  separator?: boolean;
  /**
   * One of a set of choices: `true` for the one in effect, which shows a
   * check mark, `false` for the others. Left out for a plain command.
   */
  checked?: boolean;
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

/** The rows that can be chosen now. */
const ENABLED_ITEMS = '[role="menuitem"]:not(:disabled), [role="menuitemradio"]:not(:disabled)';

export type MenuCloseReason = "escape" | "tab" | "select" | "outside";

/**
 * A small context menu in the manner of macOS: a panel with rows that the
 * pointer highlights in the accent, the shortcuts on the right, and
 * separators between groups (before an item that asks for one, and before
 * the first destructive one). It opens with its first item focused, moves
 * with the arrow keys, Home and End, follows the pointer, and closes with
 * Escape, a click elsewhere or a choice.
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

  // A menu fades in at once, without the spring of a popover.
  useLayoutEffect(() => {
    if (menu.current) springIn(menu.current, { from: 1 });
  }, []);

  useEffect(() => {
    // With every item disabled, the menu itself takes the focus, so that
    // Escape and Tab still close it.
    const first = menu.current?.querySelector<HTMLElement>(ENABLED_ITEMS);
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

  const enabled = () => [...(menu.current?.querySelectorAll<HTMLElement>(ENABLED_ITEMS) ?? [])];

  const move = (event: KeyboardEvent, step: number) => {
    event.preventDefault();
    const entries = enabled();
    const index = entries.indexOf(document.activeElement as HTMLElement);
    entries[(index + step + entries.length) % entries.length]?.focus();
  };

  const firstDanger = items.findIndex((item) => item.danger);
  // As on macOS: with a choice among the items, every label leaves room for
  // its check mark, so that the labels line up.
  const checkable = items.some((item) => item.checked !== undefined);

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
        else if (event.key === "Home" || event.key === "End") {
          event.preventDefault();
          const entries = enabled();
          (event.key === "Home" ? entries[0] : entries.at(-1))?.focus();
        } else if (event.key === "Escape" || event.key === "Tab") {
          event.preventDefault();
          onClose(event.key === "Escape" ? "escape" : "tab");
        }
      }}
    >
      {items.map((item, index) => (
        <Fragment key={item.label}>
          {index > 0 && (item.separator === true || index === firstDanger) && (
            <div role="separator" className="menu-separator" />
          )}
          <button
            type="button"
            role={item.checked === undefined ? "menuitem" : "menuitemradio"}
            aria-checked={item.checked}
            tabIndex={-1}
            className="menu-item"
            data-danger={item.danger ? true : undefined}
            data-testid={item.testId}
            disabled={item.disabled}
            onPointerMove={(event) => {
              // The pointer and the keyboard share one highlight.
              if (document.activeElement !== event.currentTarget) event.currentTarget.focus();
            }}
            onClick={() => {
              onClose("select");
              item.onSelect();
            }}
          >
            {checkable && (
              <span className="menu-check" aria-hidden="true">
                {item.checked ? "✓" : ""}
              </span>
            )}
            <span className="menu-label">{item.label}</span>
            {item.shortcut && <kbd className="menu-shortcut">{item.shortcut}</kbd>}
          </button>
        </Fragment>
      ))}
    </div>
  );
}

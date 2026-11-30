import { type ReactNode, type RefObject, useEffect, useRef } from "react";

interface PopoverProps {
  label: string;
  testId: string;
  id?: string;
  /** The button that opened it: the focus goes back there on Escape. */
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  children: ReactNode;
}

const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"]), textarea, select';

/**
 * A small panel next to the button that opened it, not modal: opens with
 * its first control focused, and closes with Escape (the focus goes back
 * to the button), a press elsewhere, or the focus leaving it.
 */
export function Popover({ label, testId, id, anchor, onClose, children }: PopoverProps) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);

  useEffect(() => {
    close.current = onClose;
  });

  useEffect(() => {
    box.current?.querySelector<HTMLElement>(FOCUSABLE)?.focus();
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node;
      // A press on the button is left to the button, which toggles.
      if (box.current?.contains(target) || anchor.current?.contains(target)) return;
      close.current();
    };
    window.addEventListener("pointerdown", onPointer, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
    };
  }, [anchor]);

  return (
    <div
      ref={box}
      id={id}
      role="dialog"
      aria-label={label}
      className="popover"
      data-testid={testId}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        onClose();
        anchor.current?.focus();
      }}
      onBlur={(event) => {
        const next = event.relatedTarget as Node | null;
        if (next === null) return;
        if (box.current?.contains(next) || anchor.current?.contains(next)) return;
        onClose();
      }}
    >
      {children}
    </div>
  );
}

import { type KeyboardEvent, type PointerEvent, useRef } from "react";

const KEY_STEP = 16;

export interface EdgeResizerProps {
  width: number;
  min: number;
  max: number;
  /** The side the panel it resizes is on: dragging away from it makes it wider. */
  side: "left" | "right";
  label: string;
  className: string;
  testId: string;
  /** While dragging. */
  onResize: (width: number) => void;
  /** Once the width is settled, to remember it. */
  onCommit: (width: number) => void;
}

/** The edge of a side panel: drag it, or use the arrow keys, to resize the panel. */
export function EdgeResizer({
  width,
  min,
  max,
  side,
  label,
  className,
  testId,
  onResize,
  onCommit,
}: EdgeResizerProps) {
  const start = useRef<{ x: number; width: number } | null>(null);
  const last = useRef(width);
  const clamp = (value: number) => Math.round(Math.min(max, Math.max(min, value)));
  // Towards the right grows a panel on the left, and shrinks one on the right.
  const direction = side === "left" ? 1 : -1;

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    start.current = { x: event.clientX, width };
    last.current = width;
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!start.current) return;
    last.current = clamp(start.current.width + direction * (event.clientX - start.current.x));
    onResize(last.current);
  };

  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    if (!start.current) return;
    start.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    onCommit(last.current);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    let next: number | null = null;
    if (event.key === "ArrowLeft") next = width - direction * KEY_STEP;
    else if (event.key === "ArrowRight") next = width + direction * KEY_STEP;
    if (next === null) return;
    event.preventDefault();
    onCommit(clamp(next));
  };

  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={width}
      className={className}
      data-testid={testId}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onKeyDown={onKeyDown}
    />
  );
}

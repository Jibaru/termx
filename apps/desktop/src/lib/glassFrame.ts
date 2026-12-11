import { type GlassFrame, setWindowGlassFrame } from "./ipc";

/**
 * Reports the frame of the floating sidebar to the Rust side, which puts
 * Liquid Glass behind it (macOS 26 and later, see `src-tauri/src/glass.rs`).
 * Frames are rounded to whole points, sent at most once a frame, and only
 * when they changed.
 */
export interface GlassFrameReporter {
  /** The element moved or changed size: report it, or `null` when gone. */
  report: (frame: GlassFrame | null) => void;
}

export function createGlassFrameReporter(
  send: (frame: GlassFrame | null) => void = sendFrame,
  schedule: (callback: () => void) => void = nextFrame,
): GlassFrameReporter {
  let pending: GlassFrame | null | undefined;
  let scheduled = false;
  let last: GlassFrame | null | undefined;
  return {
    report(frame) {
      pending = frame && roundFrame(frame);
      if (scheduled) return;
      scheduled = true;
      schedule(() => {
        scheduled = false;
        const next = pending;
        if (next === undefined || sameFrame(next, last)) return;
        last = next;
        send(next);
      });
    },
  };
}

/** The frame of `rect`, in whole points. */
export function roundFrame(rect: GlassFrame): GlassFrame {
  return {
    x: Math.round(rect.x),
    y: Math.round(rect.y),
    width: Math.round(rect.width),
    height: Math.round(rect.height),
  };
}

function sameFrame(a: GlassFrame | null, b: GlassFrame | null | undefined): boolean {
  if (a === null || b === null || b === undefined) return a === b;
  return a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
}

/**
 * Keeps the Rust side told where `element` is, until the returned function
 * is called, which reports `null` (no glass).
 */
export function watchGlassFrame(
  element: HTMLElement,
  reporter: GlassFrameReporter = createGlassFrameReporter(),
): () => void {
  const measure = () => {
    const rect = element.getBoundingClientRect();
    reporter.report({ x: rect.left, y: rect.top, width: rect.width, height: rect.height });
  };
  measure();
  const observer = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
  observer?.observe(element);
  // A move without a change of size (full screen, the inset) is seen here.
  window.addEventListener("resize", measure);
  return () => {
    observer?.disconnect();
    window.removeEventListener("resize", measure);
    reporter.report(null);
  };
}

function sendFrame(frame: GlassFrame | null): void {
  setWindowGlassFrame(frame).catch(() => {
    // Logged where it failed (`call` in ipc.ts); the glass stays where it is.
  });
}

function nextFrame(callback: () => void): void {
  if (typeof requestAnimationFrame === "function") requestAnimationFrame(callback);
  else setTimeout(callback, 0);
}

import { type RefObject, useEffect, useLayoutEffect, useRef } from "react";

import { FLIP_ID, flipMove } from "../theme/motion";

/** Marks an element whose moves are animated, with a key unique in the list. */
export const FLIP_KEY = "data-flip-key";

/** The moves this hook plays, told apart from other animations. */
function flips(element: Element): Animation[] {
  // Missing where the Web Animations API is (tests).
  if (typeof element.getAnimations !== "function") return [];
  return element.getAnimations().filter((animation) => animation.id === FLIP_ID);
}

/** The top of `element` from the top of its animated parent (or `root`). */
function topIn(root: HTMLElement, element: HTMLElement): number {
  const parent = element.parentElement?.closest<HTMLElement>(`[${FLIP_KEY}]`) ?? root;
  return element.getBoundingClientRect().top - parent.getBoundingClientRect().top;
}

interface Measured {
  element: HTMLElement;
  /** Where it is laid out. */
  top: number;
  /** How far from there it is drawn now, by a move still playing. */
  drawn: number;
}

/**
 * Where each animated element is laid out. With `settle`, a move still
 * playing ends first, and `drawn` says where it had got to; without, an
 * element that moves keeps the place it is going to, from `known`.
 */
function measure(
  root: HTMLElement,
  known: ReadonlyMap<string, number>,
  settle: boolean,
): Map<string, Measured> {
  const found = new Map<string, Measured>();
  for (const element of root.querySelectorAll<HTMLElement>(`[${FLIP_KEY}]`)) {
    const key = element.getAttribute(FLIP_KEY);
    if (key === null) continue;
    const moving = flips(element);
    const target = known.get(key);
    if (moving.length === 0) {
      found.set(key, { element, top: topIn(root, element), drawn: 0 });
    } else if (!settle && target !== undefined) {
      found.set(key, { element, top: target, drawn: 0 });
    } else {
      const drawnTop = topIn(root, element);
      for (const animation of moving) animation.cancel();
      const top = topIn(root, element);
      found.set(key, { element, top, drawn: drawnTop - top });
    }
  }
  return found;
}

function tops(measured: ReadonlyMap<string, Measured>): Map<string, number> {
  return new Map([...measured].map(([key, { top }]) => [key, top]));
}

/**
 * Animates the elements of `root` marked with `data-flip-key` to their new
 * places when `order` changes (FLIP: each is drawn where it was, then
 * springs to where it is, see `flipMove`): when `animate` says so, or when
 * `mode` changed with it (the user switched how the list is sorted). Each
 * element is measured from its nearest marked ancestor, so a row of a group
 * that moves only plays its own move within the group, and the group
 * carries it. A move that starts while another plays starts from where the
 * element is drawn. Elements that appear or go away just do. With reduced
 * motion, nothing moves.
 *
 * The places are measured when the order changes, and when the list
 * changes size (a row grows, a group closes), not at every render.
 */
export function useFlip(
  root: RefObject<HTMLElement | null>,
  order: string,
  options: { animate: boolean; mode?: string; reducedMotion?: boolean },
): void {
  const last = useRef<{ order: string; mode?: string; tops: Map<string, number> } | null>(null);
  const { animate, mode, reducedMotion } = options;

  // The list changed size with the same order: the places moved.
  useEffect(() => {
    const element = root.current;
    if (!element || typeof ResizeObserver !== "function") return;
    const observer = new ResizeObserver(() => {
      const previous = last.current;
      if (!previous) return;
      previous.tops = tops(measure(element, previous.tops, false));
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [root]);

  useLayoutEffect(() => {
    const element = root.current;
    if (!element) {
      last.current = null;
      return;
    }
    const previous = last.current;
    if (previous?.order === order) {
      // Without a way to hear of a change of size, measured every time.
      if (typeof ResizeObserver !== "function") {
        previous.tops = tops(measure(element, previous.tops, false));
      }
      previous.mode = mode;
      return;
    }
    const now = measure(element, previous?.tops ?? new Map<string, number>(), previous !== null);
    if (previous && (animate || previous.mode !== mode)) {
      for (const [key, { element: item, top, drawn }] of now) {
        const before = previous.tops.get(key);
        if (before === undefined) continue;
        const from = before + drawn;
        if (from !== top) {
          flipMove(item, 0, from - top, reducedMotion === undefined ? {} : { reducedMotion });
        }
      }
    }
    last.current = { order, mode, tops: tops(now) };
  });
}

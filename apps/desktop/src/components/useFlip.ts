import { type RefObject, useLayoutEffect, useRef } from "react";

import { FLIP_ID, flipMove } from "../theme/motion";

/** Marks an element whose moves are animated, with a key unique in the list. */
export const FLIP_KEY = "data-flip-key";

/** The moves this hook plays, told apart from other animations. */
function flips(element: Element): Animation[] {
  // Missing where the Web Animations API is (tests).
  if (typeof element.getAnimations !== "function") return [];
  return element.getAnimations().filter((animation) => animation.id === FLIP_ID);
}

/**
 * Where each animated element is laid out, from the top of its animated
 * parent (or the list). An element still moving keeps the place it was
 * going to, from `known`; with `settle`, its move ends first.
 */
function measure(
  root: HTMLElement,
  known: ReadonlyMap<string, number>,
  settle: boolean,
): Map<string, { element: HTMLElement; top: number }> {
  const found = new Map<string, { element: HTMLElement; top: number }>();
  for (const element of root.querySelectorAll<HTMLElement>(`[${FLIP_KEY}]`)) {
    const key = element.getAttribute(FLIP_KEY);
    if (key === null) continue;
    const moving = flips(element);
    const target = known.get(key);
    if (!settle && moving.length > 0 && target !== undefined) {
      found.set(key, { element, top: target });
      continue;
    }
    for (const animation of moving) animation.cancel();
    const parent = element.parentElement?.closest<HTMLElement>(`[${FLIP_KEY}]`) ?? root;
    const top = element.getBoundingClientRect().top - parent.getBoundingClientRect().top;
    found.set(key, { element, top });
  }
  return found;
}

/**
 * Animates the elements of `root` marked with `data-flip-key` to their new
 * places when `order` changes (FLIP: each is drawn where it was, then
 * springs to where it is, see `flipMove`): when `animate` says so, or when
 * `mode` changed with it (the user switched how the list is sorted). Each
 * element is measured from its nearest marked ancestor, so a row of a group
 * that moves only plays its own move within the group, and the group
 * carries it. Elements that appear or go away just do. With reduced motion,
 * nothing moves.
 */
export function useFlip(
  root: RefObject<HTMLElement | null>,
  order: string,
  options: { animate: boolean; mode?: string; reducedMotion?: boolean },
): void {
  const last = useRef<{ order: string; mode?: string; tops: Map<string, number> } | null>(null);
  const { animate, mode, reducedMotion } = options;

  useLayoutEffect(() => {
    const element = root.current;
    if (!element) {
      last.current = null;
      return;
    }
    const previous = last.current;
    const reordered = previous !== null && previous.order !== order;
    // Measured at every commit: rows grow, groups open and close.
    const now = measure(element, previous?.tops ?? new Map(), reordered);
    if (previous && reordered && (animate || previous.mode !== mode)) {
      for (const [key, { element: item, top }] of now) {
        const before = previous.tops.get(key);
        if (before !== undefined && before !== top) {
          flipMove(item, 0, before - top, reducedMotion === undefined ? {} : { reducedMotion });
        }
      }
    }
    last.current = {
      order,
      mode,
      tops: new Map([...now].map(([key, { top }]) => [key, top])),
    };
  });
}

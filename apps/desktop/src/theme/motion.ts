/**
 * The motion of termx: the durations and the easing of `styles.css`
 * (`--duration-*`, `--ease`), for code that animates from TypeScript, and a
 * spring for what appears on top of the window (popovers, the attention
 * island).
 *
 * Everything honours `prefers-reduced-motion`: with it, things fade in
 * briefly or appear at once, and nothing moves or spins.
 */

/** In milliseconds; the same values as the `--duration-*` of `styles.css`. */
export const DURATION = {
  /** The pointer comes in: a hover appears. */
  hoverIn: 80,
  /** Small things: a tooltip, a card. */
  quick: 120,
  /** The pointer leaves; a group collapses. */
  hoverOut: 150,
  /** The selection moves; lists change. */
  select: 180,
  /** One state becomes another. */
  morph: 200,
  /** The largest changes. */
  slow: 260,
} as const;

/** The easing of every transition: quick to start, gentle to land. */
export const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";

export interface SpringOptions {
  /** Stiffness of the spring, k. */
  stiffness?: number;
  /** Damping, c. Below 2·√(k·m) the spring overshoots a little. */
  damping?: number;
  mass?: number;
  /** The scale it starts from; it ends at 1. */
  from?: number;
}

/** The spring of popovers and of the island. */
export const SPRING: Required<SpringOptions> = { stiffness: 400, damping: 30, mass: 1, from: 0.96 };

/** A frame of the samples, in milliseconds. */
const STEP_MS = 1000 / 60;
/** The spring has settled once it stays this close to its rest. */
const REST = 0.001;

/**
 * The progress of a damped spring released from 0 towards 1, sampled every
 * frame until it settles: the values (1 is at rest, above 1 an overshoot)
 * and how long that takes, in milliseconds.
 */
export function springCurve(options: SpringOptions = {}): { values: number[]; duration: number } {
  const { stiffness: k, damping: c, mass: m } = { ...SPRING, ...options };
  const omega = Math.sqrt(k / m);
  const zeta = c / (2 * Math.sqrt(k * m));
  const position = (t: number): number => {
    if (zeta < 1) {
      const omegaD = omega * Math.sqrt(1 - zeta * zeta);
      return (
        1 -
        Math.exp(-zeta * omega * t) *
          (Math.cos(omegaD * t) + ((zeta * omega) / omegaD) * Math.sin(omegaD * t))
      );
    }
    // Critically damped or slower: no overshoot.
    return 1 - Math.exp(-omega * t) * (1 + omega * t);
  };
  // Settled when the envelope of the motion is below REST.
  const settle = Math.min(2, Math.log(1 / REST) / (Math.min(zeta, 1) * omega));
  const frames = Math.max(2, Math.ceil((settle * 1000) / STEP_MS));
  const values = Array.from({ length: frames + 1 }, (_, i) =>
    i === frames ? 1 : position((i * STEP_MS) / 1000),
  );
  return { values, duration: Math.round(frames * STEP_MS) };
}

/**
 * The keyframes of something that springs into view: from `from` scale
 * and transparent to its size, opaque. With reduced motion, a short fade
 * and no change of size.
 */
export function springKeyframes(options: SpringOptions & { reducedMotion?: boolean } = {}): {
  keyframes: Keyframe[];
  duration: number;
  easing: string;
} {
  if (options.reducedMotion) {
    return {
      keyframes: [{ opacity: 0 }, { opacity: 1 }],
      duration: DURATION.quick,
      easing: "linear",
    };
  }
  const from = options.from ?? SPRING.from;
  const { values, duration } = springCurve(options);
  // Opaque within the first `quick` milliseconds, while it still grows.
  const fadeEnd = Math.min(1, DURATION.quick / duration);
  const keyframes = values.map((progress, i) => {
    const offset = i / (values.length - 1);
    return {
      offset,
      opacity: Math.min(1, offset / fadeEnd),
      transform: `scale(${(from + (1 - from) * progress).toFixed(4)})`,
    };
  });
  return { keyframes, duration, easing: "linear" };
}

/** Whether the user asked the system for less motion. */
export function prefersReducedMotion(
  target: Pick<Window, "matchMedia"> | undefined = typeof window === "undefined"
    ? undefined
    : window,
): boolean {
  if (!target || typeof target.matchMedia !== "function") return false;
  return target.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Springs `element` into view (a popover, the island) and returns the
 * animation, or nothing where the Web Animations API is missing.
 */
export function springIn(
  element: Element,
  options: SpringOptions & { reducedMotion?: boolean } = {},
): Animation | undefined {
  if (typeof element.animate !== "function") return undefined;
  const reducedMotion = options.reducedMotion ?? prefersReducedMotion();
  const { keyframes, duration, easing } = springKeyframes({ ...options, reducedMotion });
  return element.animate(keyframes, { duration, easing, fill: "backwards" });
}

/**
 * The spring of rows that move to a new place in a list (the sidebar sorted
 * by recent use): near-critically damped (ζ ≈ 0.9), so a row lands without
 * bouncing, in about 300 ms.
 */
export const REORDER_SPRING: Required<Omit<SpringOptions, "from">> = {
  stiffness: 600,
  damping: 44,
  mass: 1,
};

/**
 * The keyframes of a FLIP move: from `dx`, `dy` pixels away (where the
 * element was drawn before) to where it is now, along the reorder spring.
 */
export function flipKeyframes(
  dx: number,
  dy: number,
  options: Omit<SpringOptions, "from"> = {},
): { keyframes: Keyframe[]; duration: number; easing: string } {
  const { values, duration } = springCurve({ ...REORDER_SPRING, ...options });
  const keyframes = values.map((progress, i) => {
    const left = 1 - progress;
    return {
      offset: i / (values.length - 1),
      transform: `translate(${(dx * left).toFixed(2)}px, ${(dy * left).toFixed(2)}px)`,
    };
  });
  return { keyframes, duration, easing: "linear" };
}

/**
 * Plays a FLIP move on `element`, already at its new place: it is drawn
 * where it was (`dx`, `dy` away) and springs home. Nothing with reduced
 * motion, or where the Web Animations API is missing: it is simply there.
 */
export function flipMove(
  element: Element,
  dx: number,
  dy: number,
  options: { reducedMotion?: boolean } = {},
): Animation | undefined {
  if (dx === 0 && dy === 0) return undefined;
  if (options.reducedMotion ?? prefersReducedMotion()) return undefined;
  if (typeof element.animate !== "function") return undefined;
  const { keyframes, duration, easing } = flipKeyframes(dx, dy);
  // A move that started before is replaced, from where it is now.
  const running = typeof element.getAnimations === "function" ? element.getAnimations() : [];
  for (const animation of running) {
    if (animation.id === FLIP_ID) animation.cancel();
  }
  const animation = element.animate(keyframes, { duration, easing });
  animation.id = FLIP_ID;
  return animation;
}

/** Tells the FLIP moves apart from the other animations of an element. */
export const FLIP_ID = "termx-flip";

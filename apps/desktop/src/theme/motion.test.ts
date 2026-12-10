import { describe, expect, it, vi } from "vitest";

import styles from "../styles.css?raw";
import {
  DURATION,
  EASE,
  prefersReducedMotion,
  SPRING,
  springCurve,
  springIn,
  springKeyframes,
} from "./motion";

const kebab = (name: string) => name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

describe("the motion tokens", () => {
  it("are those of styles.css", () => {
    for (const [name, ms] of Object.entries(DURATION)) {
      expect(styles).toContain(`--duration-${kebab(name)}: ${String(ms)}ms;`);
      // And nothing moves for people who ask for less motion.
      expect(styles).toContain(`--duration-${kebab(name)}: 0ms;`);
    }
    expect(styles).toContain(`--ease: ${EASE};`);
  });
});

describe("the spring", () => {
  it("goes from rest to rest, overshooting a little, in under half a second", () => {
    const { values, duration } = springCurve();

    expect(values[0]).toBe(0);
    expect(values.at(-1)).toBe(1);
    const peak = Math.max(...values);
    expect(peak).toBeGreaterThan(1);
    expect(peak).toBeLessThan(1.05);
    expect(duration).toBeGreaterThan(200);
    expect(duration).toBeLessThan(500);
  });

  it("does not overshoot when it is damped enough", () => {
    const { values } = springCurve({ stiffness: 400, damping: 60 });
    expect(Math.max(...values)).toBeLessThanOrEqual(1);
  });

  it("grows from 0.96 and fades in", () => {
    const { keyframes, easing } = springKeyframes();

    expect(SPRING).toMatchObject({ stiffness: 400, damping: 30, from: 0.96 });
    expect(easing).toBe("linear");
    expect(keyframes[0]).toMatchObject({ offset: 0, opacity: 0, transform: "scale(0.9600)" });
    expect(keyframes.at(-1)).toMatchObject({ offset: 1, opacity: 1, transform: "scale(1.0000)" });
  });

  it("only fades, briefly, with reduced motion", () => {
    const { keyframes, duration } = springKeyframes({ reducedMotion: true });

    expect(keyframes).toEqual([{ opacity: 0 }, { opacity: 1 }]);
    expect(duration).toBe(DURATION.quick);
  });

  it("animates an element, and does nothing without the Web Animations API", () => {
    const animate = vi.fn(() => ({}) as Animation);
    const element = { animate } as unknown as Element;

    springIn(element, { reducedMotion: false });

    expect(animate).toHaveBeenCalledWith(
      expect.arrayContaining([expect.objectContaining({ transform: "scale(0.9600)" })]),
      expect.objectContaining({ easing: "linear", fill: "backwards" }),
    );
    expect(springIn({} as Element)).toBeUndefined();
  });

  it("reads the preference of the system", () => {
    const matchMedia = (query: string) => ({ matches: query.includes("reduce") }) as MediaQueryList;
    expect(prefersReducedMotion({ matchMedia })).toBe(true);
    expect(prefersReducedMotion({ matchMedia: () => ({ matches: false }) as MediaQueryList })).toBe(
      false,
    );
  });
});

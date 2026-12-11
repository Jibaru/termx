// Keyframes for the cameras and the focus: values held between keys and
// eased from one key to the next, as a camera operator would.
import { Easing } from "remotion";

const ease = Easing.bezier(0.45, 0, 0.2, 1);

/** The value of keyed numbers at `t` seconds: `keys` are [t, values], in order. */
export function keyed<T extends object>(t: number, keys: [number, T][]): T {
  const first = keys[0];
  if (!first) throw new Error("no keys");
  if (t <= first[0]) return first[1];
  for (let i = 1; i < keys.length; i++) {
    const [t1, b] = keys[i]!;
    const [t0, a] = keys[i - 1]!;
    if (t <= t1) {
      const p = ease((t - t0) / (t1 - t0));
      const out: Record<string, unknown> = { ...(a as Record<string, unknown>) };
      for (const [name, value] of Object.entries(b as object)) {
        const from = (a as unknown as Record<string, unknown>)[name];
        out[name] =
          typeof value === "number" && typeof from === "number" ? from + (value - from) * p : value;
      }
      return out as T;
    }
  }
  return keys[keys.length - 1]![1];
}

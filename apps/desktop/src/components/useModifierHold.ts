import { useEffect, useState } from "react";

import type { Platform } from "../lib/platform";

/** How long the modifier is held before the key equivalents show. */
export const HOLD_MS = 300;

/** The modifier whose hold shows the key equivalents: Cmd on macOS, Ctrl elsewhere. */
export function holdKey(platform: Platform): "Meta" | "Control" {
  return platform === "macos" ? "Meta" : "Control";
}

/**
 * Whether the user holds Cmd (Ctrl elsewhere) on its own, as one does to
 * see the key equivalents of a list: `true` once it has been held for
 * `HOLD_MS` without another key (Shift aside, which the bindings of
 * Windows and Linux add), `false` again as soon as it is released, another
 * key is pressed, or the window loses the focus.
 */
export function useModifierHold(platform: Platform): boolean {
  const [held, setHeld] = useState(false);

  useEffect(() => {
    const modifier = holdKey(platform);
    let timer: ReturnType<typeof setTimeout> | null = null;
    const cancel = () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
      setHeld(false);
    };
    const onDown = (event: KeyboardEvent) => {
      if (event.key === modifier) {
        if (timer === null && !event.repeat) {
          timer = setTimeout(() => {
            timer = null;
            setHeld(true);
          }, HOLD_MS);
        }
        return;
      }
      if (event.key === "Shift") return;
      cancel();
    };
    const onUp = (event: KeyboardEvent) => {
      if (event.key === modifier) cancel();
    };
    window.addEventListener("keydown", onDown, true);
    window.addEventListener("keyup", onUp, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", onDown, true);
      window.removeEventListener("keyup", onUp, true);
      window.removeEventListener("blur", cancel);
      if (timer !== null) clearTimeout(timer);
    };
  }, [platform]);

  return held;
}

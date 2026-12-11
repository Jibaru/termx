import { useCallback, useRef } from "react";

import { watchGlassFrame } from "../lib/glassFrame";
import { useWorkbenchContext } from "../workspace/context";

/**
 * On macOS, a ref for the floating sidebar that keeps the Rust side told
 * where it is, for the Liquid Glass behind it (macOS 26 and later; the Rust
 * side ignores it on older versions). Nothing elsewhere.
 */
export function useGlassFrame(): (element: HTMLElement | null) => void {
  const { platform } = useWorkbenchContext();
  const stop = useRef<(() => void) | null>(null);
  return useCallback(
    (element: HTMLElement | null) => {
      stop.current?.();
      stop.current = null;
      if (element && platform === "macos") stop.current = watchGlassFrame(element);
    },
    [platform],
  );
}

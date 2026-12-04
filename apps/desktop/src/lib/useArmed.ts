import { useEffect, useState } from "react";

/** How long a button that allows something does nothing once it appears or what it allows changes. */
export const ARMING_DELAY_MS = 1000;

/**
 * Whether a button that allows something may be clicked: not until
 * {@link ARMING_DELAY_MS} after `key` (what it allows) last changed, so that
 * a click meant for what was there before never allows the new thing.
 */
export function useArmed(key: string): boolean {
  const [armedKey, setArmedKey] = useState<string | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => {
      setArmedKey(key);
    }, ARMING_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [key]);
  return armedKey === key;
}

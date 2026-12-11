import type { Platform } from "../lib/platform";

/** The keys of the actions every panel shares, for `platform`. */
export function panelKeys(platform: Platform): {
  enter: string;
  primaryEnter: string;
  escape: string;
} {
  return platform === "macos"
    ? { enter: "↵", primaryEnter: "⌘↵", escape: "esc" }
    : { enter: "Enter", primaryEnter: "Ctrl+Enter", escape: "Esc" };
}

import type { Platform } from "../lib/platform";

/** How `config.toml` names the keys that are not a letter, a digit or F1-F24. */
const KEY_NAMES: Record<string, string> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  BracketLeft: "bracketleft",
  BracketRight: "bracketright",
  Backslash: "backslash",
  Slash: "slash",
  Minus: "minus",
  Equal: "equal",
  Comma: "comma",
  Period: "period",
  Semicolon: "semicolon",
  Quote: "quote",
  Backquote: "backquote",
  Enter: "enter",
  Tab: "tab",
  Space: "space",
  Escape: "escape",
  Backspace: "backspace",
  Delete: "delete",
  Insert: "insert",
  Home: "home",
  End: "end",
  PageUp: "pageup",
  PageDown: "pagedown",
};

const MODIFIER_KEYS = new Set(["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "OS"]);

/** Whether the key pressed is only a modifier, to wait for the rest of the chord. */
export function isModifierOnly(event: Pick<KeyboardEvent, "key">): boolean {
  return MODIFIER_KEYS.has(event.key);
}

/** The name of the physical key `code` in a chord, or `null` for a key termx does not know. */
export function keyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code.toLowerCase();
  return KEY_NAMES[code] ?? null;
}

/** Whether a key event belongs to an input method composing a character. */
export function isComposing(event: { isComposing: boolean; keyCode?: number }): boolean {
  // 229 is what browsers report for a key an input method takes.
  return event.isComposing || event.keyCode === 229;
}

/**
 * The chord of a key event as `config.toml` writes it, so that it means
 * the same on every platform: the modifier of the shortcuts of the
 * platform (Cmd on macOS, Ctrl elsewhere) is written `mod`, which is Cmd
 * on macOS and Ctrl on Windows and Linux. `alt+shift+mod+d` captured on a
 * Mac is Ctrl+Alt+Shift+D on Linux. A chord with both Cmd and Ctrl, or the
 * Windows key, keeps their names. `null` for a key termx does not know.
 */
export function chordFromEvent(
  event: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">,
  platform: Platform,
): string | null {
  const key = keyName(event.code);
  if (key === null) return null;
  const mac = platform === "macos";
  const primary = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  const parts: string[] = [];
  if (event.ctrlKey && (mac || !primary)) parts.push("ctrl");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  if (event.metaKey && (!mac || !primary)) parts.push(mac ? "cmd" : "super");
  if (primary) parts.push("mod");
  parts.push(key);
  return parts.join("+");
}

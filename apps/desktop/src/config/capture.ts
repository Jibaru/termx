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

/**
 * The chord of a key event as `config.toml` writes it: `ctrl+alt+shift+cmd+t`
 * (`super` for the Windows key). `null` for a key termx does not know.
 */
export function chordFromEvent(
  event: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">,
  platform: Platform,
): string | null {
  const key = keyName(event.code);
  if (key === null) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("ctrl");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  if (event.metaKey) parts.push(platform === "macos" ? "cmd" : "super");
  parts.push(key);
  return parts.join("+");
}

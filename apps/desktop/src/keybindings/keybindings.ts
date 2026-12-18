import type { Platform } from "../lib/platform";
import MENU from "./menu.json";

/**
 * The keyboard shortcuts of the window, in one place.
 *
 * Every binding is plain data, so that the future `config.toml` can replace
 * any of them: `resolveBindings` takes the overrides. Nothing else in the
 * frontend decides which key does what.
 *
 * Conventions:
 *
 * - **macOS**: Cmd, which no program in a terminal ever receives.
 * - **Windows and Linux**: Ctrl+Shift, as in the terminals of those systems.
 *   Ctrl alone, Alt alone and plain keys belong to the program in the
 *   terminal: Ctrl+C, Ctrl+D, Ctrl+Z, Ctrl+R, Ctrl+L, Ctrl+B... and the
 *   shortcuts of Claude Code. `PTY_RESERVED` lists them, and a test checks
 *   that no binding takes one.
 *
 * Some bindings only apply while the focus is outside the terminal (scope
 * `outside-terminal`): F2 renames the session selected in the sidebar, but
 * in a terminal F2 belongs to the program (htop, Midnight Commander...).
 * Others only while the preview pane has the focus (scope `preview`): Cmd+F
 * or Ctrl+F searches the file shown there, and never takes the key from the
 * terminal.
 */

/** What a shortcut does. */
export type CommandId =
  | "newSession"
  | "newSiblingSession"
  | "closeSession"
  | "reopenClosedSession"
  | "splitRight"
  | "splitDown"
  | "closePane"
  | "focusPaneLeft"
  | "focusPaneRight"
  | "focusPaneUp"
  | "focusPaneDown"
  | "nextSession"
  | "previousSession"
  | "focusBack"
  | "focusForward"
  | "jumpToSession1"
  | "jumpToSession2"
  | "jumpToSession3"
  | "jumpToSession4"
  | "jumpToSession5"
  | "jumpToSession6"
  | "jumpToSession7"
  | "jumpToSession8"
  | "jumpToSession9"
  | "toggleSidebar"
  | "focusSidebar"
  | "renameSession"
  | "jumpToWaitingSession"
  | "nextWaitingSession"
  | "cycleActivityFilter"
  | "toggleSidebarSort"
  | "openActivity"
  | "openSettings"
  | "togglePreview"
  | "openChanges"
  | "previewLastPath"
  | "findInPreview"
  | "openCommandPalette"
  | "clearScrollback";

/** Where a binding applies. */
export type BindingScope = "global" | "outside-terminal" | "preview";

/**
 * A key with its modifiers. `code` is the physical key (`KeyT`, `Digit1`,
 * `BracketRight`, `ArrowLeft`, `F2`), so a binding holds whatever the
 * keyboard layout and Shift do to the character.
 */
export interface KeyChord {
  code: string;
  meta?: boolean;
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export interface Binding {
  command: CommandId;
  chord: KeyChord;
  scope: BindingScope;
}

/** What the user can see about a command: its name, for menus and tooltips. */
export const COMMAND_LABELS: Record<CommandId, string> = {
  newSession: "New session…",
  newSiblingSession: "New Claude session in the same project",
  closeSession: "Close session",
  reopenClosedSession: "Reopen the session closed last",
  splitRight: "Split right",
  splitDown: "Split down",
  closePane: "Close pane",
  focusPaneLeft: "Focus the pane on the left",
  focusPaneRight: "Focus the pane on the right",
  focusPaneUp: "Focus the pane above",
  focusPaneDown: "Focus the pane below",
  nextSession: "Next session",
  previousSession: "Previous session",
  focusBack: "Back to the session focused before",
  focusForward: "Forward to the session focused next",
  jumpToSession1: "Go to session 1",
  jumpToSession2: "Go to session 2",
  jumpToSession3: "Go to session 3",
  jumpToSession4: "Go to session 4",
  jumpToSession5: "Go to session 5",
  jumpToSession6: "Go to session 6",
  jumpToSession7: "Go to session 7",
  jumpToSession8: "Go to session 8",
  jumpToSession9: "Go to session 9",
  toggleSidebar: "Show or hide the sidebar",
  focusSidebar: "Go to the sidebar",
  renameSession: "Rename session",
  jumpToWaitingSession: "Go to the session waiting longest",
  nextWaitingSession: "Next session that needs you",
  cycleActivityFilter: "Filter the sidebar: all, waiting, working, done or failed",
  toggleSidebarSort: "Sort the sidebar: manual or recently used",
  openActivity: "Open the activity inbox",
  openSettings: "Settings",
  togglePreview: "Show or hide the preview",
  openChanges: "Show the changes of the repository",
  previewLastPath: "Preview the last file path printed",
  findInPreview: "Find in the preview",
  openCommandPalette: "Command palette",
  clearScrollback: "Clear the screen and the scrollback",
};

const JUMPS = [1, 2, 3, 4, 5, 6, 7, 8, 9] as const;

function jumpCommand(n: (typeof JUMPS)[number]): CommandId {
  return `jumpToSession${String(n)}` as CommandId;
}

/** The bindings termx ships with on `platform`. */
export function defaultBindings(platform: Platform): Binding[] {
  const mac = platform === "macos";
  // The modifier of every shortcut: Cmd on macOS, Ctrl+Shift elsewhere.
  const primary: Omit<KeyChord, "code"> = mac ? { meta: true } : { ctrl: true, shift: true };
  const chord = (code: string, extra: Omit<KeyChord, "code"> = {}): KeyChord => ({
    code,
    ...primary,
    ...extra,
  });
  const global = (command: CommandId, key: KeyChord): Binding => ({
    command,
    chord: key,
    scope: "global",
  });

  return [
    global("newSession", chord("KeyT", mac ? { shift: true } : {})),
    global("newSiblingSession", chord("KeyN", mac ? { shift: true } : {})),
    global("closeSession", chord("KeyW", mac ? { shift: true } : {})),
    // Undo the close. Not Shift+Cmd+T or Ctrl+Shift+T, as in browsers: that
    // is a new session. Not Cmd+Z or Shift+Cmd+Z on macOS: the Edit menu
    // undoes and redoes text with them. Option+Cmd+T is "the other T";
    // Ctrl+Shift+Z elsewhere, which no program receives as anything but
    // Ctrl+Z.
    global("reopenClosedSession", mac ? chord("KeyT", { alt: true }) : chord("KeyZ")),
    global("splitRight", chord("KeyD")),
    global("splitDown", mac ? chord("KeyD", { shift: true }) : chord("KeyE")),
    // Cmd+W on macOS closes a pane, never the window (see `src-tauri/src/quit.rs`).
    global("closePane", mac ? { code: "KeyW", meta: true } : chord("KeyW", { alt: true })),
    global("focusPaneLeft", focusChord(mac, "ArrowLeft")),
    global("focusPaneRight", focusChord(mac, "ArrowRight")),
    global("focusPaneUp", focusChord(mac, "ArrowUp")),
    global("focusPaneDown", focusChord(mac, "ArrowDown")),
    global("nextSession", chord("BracketRight", mac ? { shift: true } : {})),
    global("previousSession", chord("BracketLeft", mac ? { shift: true } : {})),
    // Back and forward through the sessions focused, as in a browser:
    // Cmd+[ and Cmd+] on macOS. Elsewhere not Alt+Left and Alt+Right, the
    // word moves of readline, zsh and fish, nor Ctrl+- (Ctrl+_ is undo in
    // readline and Claude Code): Alt+Shift+Left and Alt+Shift+Right, which
    // shells and Claude Code leave unbound.
    global("focusBack", mac ? chord("BracketLeft") : { code: "ArrowLeft", alt: true, shift: true }),
    global(
      "focusForward",
      mac ? chord("BracketRight") : { code: "ArrowRight", alt: true, shift: true },
    ),
    ...JUMPS.map((n) => global(jumpCommand(n), chord(`Digit${String(n)}`))),
    // Ctrl+B is the readline and tmux key: elsewhere it is Ctrl+Shift+B.
    global("toggleSidebar", chord("KeyB")),
    global("focusSidebar", chord("Digit0")),
    // A for attention, Cmd+Shift+A or Ctrl+Shift+A. Not U: Ctrl+Shift+U
    // starts the Unicode input of GTK and IBus on Linux, which keeps the key.
    // Pressed again, it goes on to the next session that waits.
    global("jumpToWaitingSession", chord("KeyA", mac ? { shift: true } : {})),
    // `nextWaitingSession` has no key of its own: it is in the menu, and a
    // key can be given to it in the configuration.
    // Cmd+. cycles the filter of the sidebar (Ctrl+Shift+. elsewhere: Ctrl+.
    // alone is read by some programs). The inbox is Shift+Cmd+I, I for inbox;
    // elsewhere Ctrl+Shift+L, L for list: Ctrl+Shift+I opens the developer
    // tools of WebView2 and WebKitGTK in debug builds.
    global("cycleActivityFilter", chord("Period")),
    global("openActivity", mac ? chord("KeyI", { shift: true }) : chord("KeyL")),
    { command: "renameSession", chord: { code: "F2" }, scope: "outside-terminal" },
    // Cmd+, as in every Mac application; Ctrl+, elsewhere, which no
    // terminal program reads.
    global("openSettings", mac ? { code: "Comma", meta: true } : { code: "Comma", ctrl: true }),
    // G for Git, O for open. Ctrl+Shift+G and O are free in the terminals
    // of Windows and Linux, and take nothing from a program: it never
    // receives Ctrl with Shift as anything but Ctrl. The preview is
    // Option+Cmd+P on macOS (Shift+Cmd+P is the command palette) and
    // Ctrl+Shift+Y elsewhere, a letter no termx shortcut and no GTK or IBus
    // input method takes: not Ctrl+Shift+Alt+P, which AltGr+Shift+P types
    // on some layouts of Windows.
    global("togglePreview", mac ? chord("KeyP", { alt: true }) : chord("KeyY")),
    global("openChanges", chord("KeyG", mac ? { shift: true } : {})),
    global("previewLastPath", chord("KeyO", mac ? { shift: true } : {})),
    // As in Visual Studio Code and Windows Terminal: Shift+Cmd+P,
    // Ctrl+Shift+P.
    global("openCommandPalette", chord("KeyP", mac ? { shift: true } : {})),
    // As in Terminal.app and iTerm2 (Cmd+K), and Konsole (Ctrl+Shift+K).
    global("clearScrollback", chord("KeyK")),
    // Only in the preview pane: in a terminal, Ctrl+F is the program's.
    {
      command: "findInPreview",
      chord: mac ? { code: "KeyF", meta: true } : { code: "KeyF", ctrl: true },
      scope: "preview",
    },
  ];
}

/**
 * Cmd+Option+arrow on macOS, Ctrl+Shift+arrow elsewhere. Not Ctrl+Alt+arrow:
 * GNOME switches workspaces with it, and Intel graphics drivers on Windows
 * rotate the screen, before termx ever sees the key.
 */
function focusChord(mac: boolean, code: string): KeyChord {
  return mac ? { code, meta: true, alt: true } : { code, ctrl: true, shift: true };
}

/**
 * The bindings of `platform` with the user's `overrides` applied: a chord
 * given for a command replaces its default, and `null` removes it.
 */
export function resolveBindings(
  platform: Platform,
  overrides: Partial<Record<CommandId, KeyChord | null>> = {},
): Binding[] {
  const result: Binding[] = [];
  for (const binding of defaultBindings(platform)) {
    if (!(binding.command in overrides)) {
      result.push(binding);
      continue;
    }
    const chord = overrides[binding.command];
    if (chord) result.push({ ...binding, chord });
  }
  return result;
}

/** The parts of a key event a binding looks at. */
export type KeyEventLike = Pick<
  KeyboardEvent,
  "code" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey" | "isComposing"
> & { keyCode?: number };

export function chordMatches(chord: KeyChord, event: KeyEventLike): boolean {
  return (
    chord.code === event.code &&
    Boolean(chord.meta) === event.metaKey &&
    Boolean(chord.ctrl) === event.ctrlKey &&
    Boolean(chord.shift) === event.shiftKey &&
    Boolean(chord.alt) === event.altKey
  );
}

/**
 * The command `event` triggers, if any. `inTerminal` says whether the focus
 * is in a terminal, where only `global` bindings apply; `inPreview` whether
 * it is in the preview pane, the only place `preview` bindings apply.
 * Nothing is matched during a composition (input methods, dead keys).
 */
export function matchBinding(
  bindings: readonly Binding[],
  event: KeyEventLike,
  inTerminal: boolean,
  inPreview = false,
): CommandId | null {
  if (event.isComposing || event.keyCode === 229) return null;
  for (const binding of bindings) {
    if (inTerminal && binding.scope !== "global") continue;
    if (binding.scope === "preview" && !inPreview) continue;
    if (chordMatches(binding.chord, event)) return binding.command;
  }
  return null;
}

const KEY_NAMES: Record<string, string> = {
  BracketRight: "]",
  BracketLeft: "[",
  Comma: ",",
  Period: ".",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
};

function keyName(code: string): string {
  if (code in KEY_NAMES) return KEY_NAMES[code] ?? code;
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  return code;
}

/** How a chord is written in menus and tooltips: `⌘⇧T` or `Ctrl+Shift+T`. */
export function formatChord(chord: KeyChord, platform: Platform): string {
  const key = keyName(chord.code);
  if (platform === "macos") {
    return `${chord.ctrl ? "⌃" : ""}${chord.alt ? "⌥" : ""}${chord.shift ? "⇧" : ""}${
      chord.meta ? "⌘" : ""
    }${key}`;
  }
  const parts: string[] = [];
  if (chord.ctrl) parts.push("Ctrl");
  if (chord.alt) parts.push("Alt");
  if (chord.shift) parts.push("Shift");
  if (chord.meta) parts.push("Win");
  parts.push(key);
  return parts.join("+");
}

/** The shortcut of `command`, written for the user, or `null` without one. */
export function shortcutOf(
  bindings: readonly Binding[],
  command: CommandId,
  platform: Platform,
): string | null {
  const binding = bindings.find((candidate) => candidate.command === command);
  return binding ? formatChord(binding.chord, platform) : null;
}

/**
 * Keys that must always reach the program in the terminal, on every
 * platform. No `global` binding may match one of them.
 *
 * - Control keys of shells and editors: Ctrl+A to Ctrl+Z, Ctrl+digits
 *   (several are legacy control codes), Ctrl+[ ] \ / _ and Ctrl+Space.
 * - Claude Code: Escape, Shift+Tab (mode), Ctrl+R (history), Ctrl+O
 *   (transcript), Ctrl+T (tasks), Ctrl+B (background), Ctrl+G (editor),
 *   Ctrl+V (paste an image), Ctrl+_ (undo), Ctrl+J, Alt+P and Alt+T, Alt+V,
 *   Shift+Enter and Alt+Enter (new line).
 * - Meta (Alt or Option) with a letter, digit or arrow: readline and emacs.
 * - Plain navigation and function keys, and Ctrl or Shift with the arrows.
 */
export const PTY_RESERVED: readonly KeyChord[] = (() => {
  const keys: KeyChord[] = [];
  const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("").map((letter) => `Key${letter}`);
  const digits = "0123456789".split("").map((digit) => `Digit${digit}`);
  const punctuation = ["BracketLeft", "BracketRight", "Backslash", "Slash", "Minus", "Space"];
  for (const code of [...letters, ...digits, ...punctuation]) {
    keys.push({ code, ctrl: true });
    keys.push({ code, alt: true });
    keys.push({ code });
    keys.push({ code, shift: true });
  }
  // Ctrl+_ is typed with Shift on most layouts.
  keys.push({ code: "Minus", ctrl: true, shift: true });
  const navigation = [
    "Escape",
    "Tab",
    "Enter",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    ...Array.from({ length: 12 }, (_, index) => `F${String(index + 1)}`),
  ];
  for (const code of navigation) {
    keys.push({ code });
    keys.push({ code, shift: true });
    keys.push({ code, ctrl: true });
    keys.push({ code, alt: true });
  }
  return keys;
})();

/**
 * A chord as an accelerator of the menu bar (Tauri's format, with the
 * physical key): `Shift+Cmd+KeyT`.
 */
export function chordToAccelerator(chord: KeyChord): string {
  const parts: string[] = [];
  if (chord.ctrl) parts.push("Ctrl");
  if (chord.alt) parts.push("Alt");
  if (chord.shift) parts.push("Shift");
  if (chord.meta) parts.push("Cmd");
  parts.push(chord.code);
  return parts.join("+");
}

/** An item of the menu bar of macOS (`menu.json`, read by the Rust side too). */
export interface MenuEntry {
  command: CommandId;
  label: string;
  menu: "App" | "File" | "View";
  section: number;
}

export const MENU_ENTRIES = MENU as MenuEntry[];

/**
 * The shortcut of each item of the menu bar, from the bindings: the menu
 * shows, and binds, the keys the window uses. A command bound only
 * outside the terminal (F2) gets none: the menu would take the key from
 * the program in the terminal.
 */
export function menuShortcuts(
  bindings: readonly Binding[],
): { command: CommandId; accelerator: string | null }[] {
  return MENU_ENTRIES.map(({ command }) => {
    const binding = bindings.find(
      (candidate) => candidate.command === command && candidate.scope === "global",
    );
    return { command, accelerator: binding ? chordToAccelerator(binding.chord) : null };
  });
}

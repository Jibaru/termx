import { chordFromEvent, keyName } from "../config/capture";
import { actions } from "../config/schema";
import {
  type Binding,
  chordMatches,
  COMMAND_LABELS,
  type CommandId,
  formatChord,
  type KeyChord,
} from "../keybindings/keybindings";
import type { Config, ConfigChangeOp } from "../lib/ipc";
import type { Platform } from "../lib/platform";

/**
 * Changing the shortcut of a command from the palette: the chord pressed,
 * what it would take from another command, and the changes of
 * `config.toml` that do it. The Rust side still checks every change, as it
 * does for the settings (a key the terminal needs is refused there).
 */

/** The key of `command` in `[keybindings]`: `newSession` is `new_session`. */
export function configKeyOf(command: CommandId): string {
  return actions().find((action) => action.command === command)?.key ?? toSnakeCase(command);
}

function toSnakeCase(command: string): string {
  return command.replace(/[A-Z0-9]/g, (letter) => `_${letter.toLowerCase()}`);
}

/** The parts of a key event a chord is read from. */
export type ChordEvent = Pick<
  KeyboardEvent,
  "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"
>;

/** The chord of a key event, as bindings hold it. */
export function chordOfEvent(event: ChordEvent): KeyChord {
  return {
    code: event.code,
    ...(event.metaKey ? { meta: true } : {}),
    ...(event.ctrlKey ? { ctrl: true } : {}),
    ...(event.shiftKey ? { shift: true } : {}),
    ...(event.altKey ? { alt: true } : {}),
  };
}

/** `chord` as `config.toml` writes it on `platform` (`mod+shift+t`), or `null`. */
export function chordText(chord: KeyChord, platform: Platform): string | null {
  return chordFromEvent(
    {
      code: chord.code,
      ctrlKey: Boolean(chord.ctrl),
      altKey: Boolean(chord.alt),
      shiftKey: Boolean(chord.shift),
      metaKey: Boolean(chord.meta),
    },
    platform,
  );
}

/** How `config.toml` holds the bindings the user set: `[keybindings]`. */
export type RawBindings = Config["keybindings"];

/**
 * `chord` as `config.toml` writes it for `platform` alone, with the names
 * of that platform: `cmd+e` on macOS, `ctrl+shift+e` elsewhere.
 */
export function platformChordText(chord: KeyChord, platform: Platform): string | null {
  const key = keyName(chord.code);
  if (key === null) return null;
  const parts: string[] = [];
  if (chord.ctrl) parts.push("ctrl");
  if (chord.alt) parts.push("alt");
  if (chord.shift) parts.push("shift");
  if (chord.meta) parts.push(platform === "macos" ? "cmd" : "super");
  parts.push(key);
  return parts.join("+");
}

/**
 * The value that binds `text` on `platform` only, the other platforms
 * keeping what the file gives them (`raw`), or their default.
 */
function onlyOn(platform: Platform, text: string, raw: RawBindings[string] | undefined) {
  const others =
    raw === undefined
      ? {}
      : typeof raw === "string"
        ? { macos: raw, windows: raw, linux: raw }
        : { ...raw };
  return { ...others, [platform]: text };
}

/** What pressing a chord for a command would do. */
export type RebindPlan =
  /** A key termx cannot bind. */
  | { kind: "unknownKey" }
  /** The command has this chord already. */
  | { kind: "unchanged"; shown: string }
  /**
   * Nothing else has it: `changes` give it to the command, for every
   * platform (`mod` is Cmd on macOS and Ctrl elsewhere). Should the Rust
   * side refuse them, `fallback` gives it on this platform only: `mod+e`
   * is Cmd+E on a Mac but Ctrl+E, a key of the terminal, elsewhere.
   */
  | { kind: "set"; shown: string; changes: ConfigChangeOp[]; fallback: ConfigChangeOp[] }
  /**
   * Another command has it. `changes` (or `fallback`) swap the two: the
   * other command takes the old chord of this one, or none if it had none.
   */
  | {
      kind: "conflict";
      shown: string;
      other: CommandId;
      otherLabel: string;
      /** The old chord of the command, which the other one would take. */
      previous: string | null;
      changes: ConfigChangeOp[];
      fallback: ConfigChangeOp[];
    };

/**
 * What pressing `event` while changing the shortcut of `command` would do.
 * `raw` is `[keybindings]` as the file has it, so that a chord for this
 * platform alone keeps those of the others.
 */
export function planRebind(
  command: CommandId,
  event: ChordEvent,
  bindings: readonly Binding[],
  platform: Platform,
  raw: RawBindings = {},
): RebindPlan {
  const text = chordFromEvent(event, platform);
  if (text === null) return { kind: "unknownKey" };
  const chord = chordOfEvent(event);
  const shown = formatChord(chord, platform);
  // Read field by field: the fields of a real `KeyboardEvent` are getters
  // of its prototype, which spreading it would lose.
  const keyed = {
    code: event.code,
    ctrlKey: event.ctrlKey,
    altKey: event.altKey,
    shiftKey: event.shiftKey,
    metaKey: event.metaKey,
    isComposing: false,
  };
  const current = bindings.find((binding) => binding.command === command);
  if (current && chordMatches(current.chord, keyed)) return { kind: "unchanged", shown };
  const key = `keybindings.${configKeyOf(command)}`;
  const set: ConfigChangeOp = { op: "set", key, value: text };
  const setHere: ConfigChangeOp = {
    op: "set",
    key,
    value: onlyOn(platform, platformChordText(chord, platform) ?? text, raw[configKeyOf(command)]),
  };
  const taken = bindings.find(
    (binding) => binding.command !== command && chordMatches(binding.chord, keyed),
  );
  if (!taken) return { kind: "set", shown, changes: [set], fallback: [setHere] };
  const otherKey = configKeyOf(taken.command);
  const previousText = current ? chordText(current.chord, platform) : null;
  const previousHere = current ? platformChordText(current.chord, platform) : null;
  return {
    kind: "conflict",
    shown,
    other: taken.command,
    otherLabel: COMMAND_LABELS[taken.command],
    previous: current ? formatChord(current.chord, platform) : null,
    changes: [set, { op: "set", key: `keybindings.${otherKey}`, value: previousText ?? "none" }],
    fallback: [
      setHere,
      {
        op: "set",
        key: `keybindings.${otherKey}`,
        value: onlyOn(platform, previousHere ?? "none", raw[otherKey]),
      },
    ],
  };
}

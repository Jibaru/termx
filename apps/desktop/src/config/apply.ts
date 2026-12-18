import type { AgentDisplay } from "../agents/identity";
import { DEFAULT_HOVER_SETTINGS, type HoverSettings } from "../filePreview/hoverStore";
import {
  type Binding,
  COMMAND_LABELS,
  type CommandId,
  type KeyChord,
  resolveBindings,
} from "../keybindings/keybindings";
import type { Config, ConfigKeyChord, ConfigThemes, ResolvedTheme } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { clampSidebarWidth } from "../lib/sidebarWidth";
import {
  DEFAULT_TERMINAL_CONFIG,
  DEFAULT_TERMINAL_THEME,
  type TerminalConfig,
  type TerminalTheme,
} from "../terminal/config";
import { DEFAULT_PALETTE, type Palette, type PaletteRole } from "../theme/palette";

/**
 * What each module of the window takes from the configuration: plain
 * functions from `config.toml`, as the Rust side sends it, to the types the
 * modules already had (`TerminalConfig`, `Palette`, `Binding`...).
 */

/**
 * The fonts tried after the one of `font.family`: the default of the
 * terminal on this platform (`theme/fonts.ts`).
 */
export const FALLBACK_FONTS = DEFAULT_TERMINAL_CONFIG.fontFamily;

/**
 * The CSS font list for `font.family`: the font, then the default of the
 * platform. An empty value is the default alone; a value that is already a
 * list (it has a comma or quotes) is used as it is.
 */
export function fontStack(family: string): string {
  const trimmed = family.trim();
  if (trimmed === "") return DEFAULT_TERMINAL_CONFIG.fontFamily;
  if (/[,"']/.test(trimmed)) return trimmed;
  return `"${trimmed}", ${FALLBACK_FONTS}`;
}

/** The theme in effect: the dark or the light one of a theme that follows the system. */
export function activeTheme(themes: ConfigThemes, systemIsDark: boolean): ResolvedTheme {
  return !themes.followSystem || systemIsDark ? themes.dark : themes.light;
}

/** The colours of the window in `theme`; a role it lacks keeps the default. */
export function paletteOf(theme: ResolvedTheme): Palette {
  const palette = { ...DEFAULT_PALETTE };
  for (const role of Object.keys(DEFAULT_PALETTE) as PaletteRole[]) {
    const colour = theme.ui[role];
    if (typeof colour === "string") palette[role] = colour;
  }
  return palette;
}

/** The colours of the terminal in `theme`; a role it lacks keeps the default. */
export function terminalThemeOf(theme: ResolvedTheme): TerminalTheme {
  const colours = { ...DEFAULT_TERMINAL_THEME };
  for (const role of Object.keys(DEFAULT_TERMINAL_THEME) as (keyof TerminalTheme)[]) {
    const colour = theme.terminal[role];
    if (typeof colour === "string") colours[role] = colour;
  }
  return colours;
}

/** The look and behaviour of the terminal for `config` in `theme`. */
export function terminalConfigOf(config: Config, theme: ResolvedTheme): TerminalConfig {
  return {
    ...DEFAULT_TERMINAL_CONFIG,
    fontFamily: fontStack(config.font.family),
    fontSize: config.font.size,
    lineHeight: config.font.line_height,
    scrollback: config.terminal.scrollback,
    cursorBlink: config.terminal.cursor_blink,
    cursorStyle: config.terminal.cursor_style,
    optionAsMeta: config.terminal.option_as_meta,
    renderer: config.terminal.renderer,
    allowOsc52Write: config.terminal.osc52_write,
    copyOnSelect: config.terminal.copy_on_select,
    theme: terminalThemeOf(theme),
  };
}

function isCommand(command: string): command is CommandId {
  return command in COMMAND_LABELS;
}

/**
 * The key bindings of the window: the chord of every command as the Rust
 * side resolved it from the file. A command it does not name keeps its
 * default.
 */
export function bindingsOf(
  platform: Platform,
  keybindings: Record<string, ConfigKeyChord | null>,
): Binding[] {
  const overrides: Partial<Record<CommandId, KeyChord | null>> = {};
  for (const [command, chord] of Object.entries(keybindings)) {
    if (isCommand(command)) overrides[command] = chord;
  }
  const resolved = resolveBindings(platform, overrides);
  // A command without a default (`nextWaitingSession`) can be given a key.
  for (const [command, chord] of Object.entries(overrides)) {
    if (chord && !resolved.some((binding) => binding.command === command)) {
      resolved.push({ command: command as CommandId, chord, scope: "global" });
    }
  }
  return resolved;
}

/** The card shown when the pointer rests on a path: `[preview]` of `config.toml`. */
export function hoverSettingsOf(config: Config): HoverSettings {
  // A configuration from an older Rust side has no `[preview]`: the defaults.
  const preview = (config as Partial<Config>).preview;
  return {
    enabled: preview?.hover ?? DEFAULT_HOVER_SETTINGS.enabled,
    delayMs: preview?.hover_delay_ms ?? DEFAULT_HOVER_SETTINGS.delayMs,
  };
}

/** The sidebar at start, and its width. */
export function sidebarOf(config: Config): { width: number; visible: boolean } {
  return { width: clampSidebarWidth(config.sidebar.width), visible: config.sidebar.visible };
}

/** How the coding agent of a session is shown: `sidebar.agent`. */
export function agentDisplayOf(config: Config): AgentDisplay {
  // A configuration from an older Rust side has no `sidebar.agent`.
  const value = (config.sidebar as Partial<Config["sidebar"]> | undefined)?.agent;
  return value === "off" || value === "logo" ? value : "name";
}

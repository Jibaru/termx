import type { Platform } from "../lib/platform";

/**
 * The fonts of termx, by platform.
 *
 * - macOS: the system fonts, SF Pro for the window (`-apple-system`) and SF
 *   Mono for the terminal (`ui-monospace`).
 * - Windows and Linux: Inter for the window and JetBrains Mono for the
 *   terminal, bundled (`fonts.css`), so that termx looks the same whatever
 *   fonts the system has.
 *
 * `font.family` of `config.toml` goes before the default of the terminal
 * (`config/apply.ts`): the user's font wins, and these catch what it lacks.
 * MesloLGS NF, the font Powerline prompts ask for, comes right after the
 * default: when it is installed, the symbols of such a prompt are drawn
 * from it.
 */

/** The bundled fonts, under the names `fonts.css` gives them. */
export const BUNDLED_UI_FONT = "Inter Variable";
export const BUNDLED_MONO_FONT = "JetBrains Mono Variable";

const MAC_UI = '-apple-system, BlinkMacSystemFont, system-ui, "Helvetica Neue", sans-serif';
const OTHER_UI = `"${BUNDLED_UI_FONT}", system-ui, "Segoe UI", Roboto, "Noto Sans", sans-serif`;

const MAC_MONO = 'ui-monospace, "SF Mono", "MesloLGS NF", Menlo, monospace';
const OTHER_MONO = `"${BUNDLED_MONO_FONT}", "MesloLGS NF", "Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace`;

/** The CSS font list of the window on `platform`. */
export function uiFontStack(platform: Platform): string {
  return platform === "macos" ? MAC_UI : OTHER_UI;
}

/** The CSS font list of the terminal on `platform`, when `font.family` names none. */
export function terminalFontStack(platform: Platform): string {
  return platform === "macos" ? MAC_MONO : OTHER_MONO;
}

/** What `loadFonts` needs of `document.fonts`. */
export type FontLoader = Pick<FontFaceSet, "load">;

/**
 * Loads the bundled fonts that `platform` uses, so that a terminal opened
 * afterwards measures its cells with the right font: xterm.js measures
 * them once, when it opens, and a font that arrives later would leave the
 * grid too wide or too narrow.
 *
 * Resolves after `timeoutMs` at the latest, and never rejects: a font that
 * cannot be loaded leaves the fallback, which is better than no window.
 * On macOS there is nothing to load.
 */
export async function loadFonts(
  platform: Platform,
  { timeoutMs = 2000, fonts }: { timeoutMs?: number; fonts?: FontLoader } = {},
): Promise<void> {
  if (platform === "macos") return;
  const loader = fonts ?? (typeof document === "undefined" ? undefined : document.fonts);
  if (!loader) return;
  const loads = [
    [`400 13px "${BUNDLED_UI_FONT}"`],
    [`400 14px "${BUNDLED_MONO_FONT}"`],
    [`700 14px "${BUNDLED_MONO_FONT}"`],
    // Box drawing, which full-screen programs draw their frames with.
    [`400 14px "${BUNDLED_MONO_FONT}"`, "\u2500\u2502\u250c\u2588"],
  ].map(([font = "", text]) => loader.load(font, text).catch(() => []));
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<void>((resolve) => {
    timer = setTimeout(resolve, timeoutMs);
  });
  try {
    await Promise.race([Promise.all(loads).then(() => undefined), timeout]);
  } finally {
    clearTimeout(timer);
  }
}

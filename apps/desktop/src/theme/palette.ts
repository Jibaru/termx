/**
 * The colours of termx, by role: one palette for the window and the
 * terminal, so that the two look like one product.
 *
 * Graphite: neutral greys and a single accent, blue. Amber (`attention`)
 * means a session needs the user and red (`danger`) that something failed;
 * nothing else in the window is saturated. The ANSI colours are for what
 * programs print in the terminal (`terminal/config.ts`), never for the
 * window.
 *
 * - The CSS custom properties of `styles.css` (`--color-<role>`) hold these
 *   values, for the first paint; `palette.test.ts` keeps the two equal.
 * - `styles.css` builds its tokens on top of them: the labels
 *   (`--label`, `--label-2`, `--label-3`), the fills and the materials,
 *   which take their hierarchy from the alpha of the text colour rather
 *   than from borders. `applyPalette` sets the channels they need
 *   (`--color-<role>-rgb`).
 * - The terminal shares the background and the text (`terminal/config.ts`).
 * - `applyPalette` overrides any of them at run time, from the theme of
 *   `config.toml`.
 * - Every colour an icon or a mark is drawn in keeps 3:1 or more against the
 *   sidebar, a selected row and a hovered row, and text 4.5:1; the test
 *   computes it, so an edit cannot break it unnoticed.
 */

export interface Palette {
  /** Behind everything: the main area and the terminal. */
  bg: string;
  /** The sidebar and the pane headers. */
  surface: string;
  /** Menus and dialogs. */
  surfaceRaised: string;
  /** A row under the pointer. */
  hover: string;
  /** The row of the session in the focused pane. */
  selected: string;
  border: string;
  borderStrong: string;
  /** Marks that carry meaning without a colour of their own. */
  indicator: string;
  text: string;
  textMuted: string;

  /** Links, focus, selection, the primary button. */
  accent: string;
  /** Behind white text: the primary button. */
  accentStrong: string;
  /** Something is on its way: starting, working, the progress a program reports. */
  info: string;
  /** It went well: running, exited cleanly, done. */
  success: string;
  /** It went wrong: an error code, a failure, a program that reported an error. */
  danger: string;
  /** Behind white text: the destructive button. */
  dangerStrong: string;
  /** It runs, but something is off. */
  warning: string;
  /**
   * It cannot go on without the user (a permission, a sign-in, an answer):
   * the loudest colour.
   */
  attention: string;
  /** Text on `attention`. */
  attentionText: string;
  /** Behind a row that waits for the user: a tint of `attention`. */
  attentionBg: string;
  /** Nothing to report: dormant, unknown. */
  muted: string;

  kindClaude: string;
  kindShell: string;
  kindBackground: string;

  /** The banners, opaque. */
  infoBg: string;
  warningBg: string;
  warningText: string;
  dangerBg: string;
  dangerText: string;

  /** The preview pane: the line a link pointed at. */
  lineHighlight: string;
  /** A match of the search in a file, and the one the search is on. */
  findMatch: string;
  findMatchActive: string;
  /** Lines that just changed on disk, for a moment. */
  flash: string;
  /** Behind the added and the removed lines of a diff. */
  diffAddBg: string;
  diffDelBg: string;
  /**
   * The marks of the added and the removed lines of a diff: green and red,
   * whatever the accent is, so that a diff reads the same everywhere.
   */
  diffAdd: string;
  diffRemove: string;

  /** Markdown: headings, inline code and its background, the bar of a quote. */
  mdHeading: string;
  mdCode: string;
  mdCodeBg: string;
  mdQuote: string;

  /** Code, by what each piece of it is. */
  syntaxKeyword: string;
  syntaxString: string;
  syntaxComment: string;
  syntaxNumber: string;
  syntaxFunction: string;
  syntaxType: string;
  syntaxConstant: string;
  syntaxTag: string;
  syntaxAttribute: string;
}

export const DEFAULT_PALETTE: Palette = {
  bg: "#18181b",
  surface: "#26262a",
  surfaceRaised: "#2a2a2e",
  hover: "#313135",
  selected: "#1c3454",
  border: "#323236",
  borderStrong: "#4a4a50",
  indicator: "#8e8e93",
  text: "#ececee",
  textMuted: "#9e9ea5",

  // The one accent: a blue a step lighter than the macOS one, which keeps
  // 4.5:1 as text on every surface.
  accent: "#3d96ff",
  accentStrong: "#0a63c9",
  // Working and done are the accent: one colour for "fine".
  info: "#3d96ff",
  success: "#3d96ff",
  // Failure.
  danger: "#ff6259",
  dangerStrong: "#c8281e",
  // Amber: the session needs the user.
  warning: "#ff9f0a",
  attention: "#ff9f0a",
  attentionText: "#18181b",
  attentionBg: "#3d3123",
  muted: "#8e8e93",

  // Kinds are told apart by the shape of their icon, not by a colour.
  kindClaude: "#9a9aa1",
  kindShell: "#9a9aa1",
  kindBackground: "#9a9aa1",

  infoBg: "#1b2c42",
  warningBg: "#3a2b12",
  warningText: "#ffd9a0",
  dangerBg: "#401c1c",
  dangerText: "#ffcdc8",

  // Dark tints, so that every colour of code stays readable on them.
  lineHighlight: "#1c2a3b",
  findMatch: "#2a2610",
  findMatchActive: "#322c0e",
  flash: "#1c2d1c",
  diffAddBg: "#153020",
  diffDelBg: "#3d1c20",
  diffAdd: "#4ec96f",
  diffRemove: "#ff6b6b",

  // xterm 117 and 222.
  mdHeading: "#87d7ff",
  mdCode: "#ffd787",
  mdCodeBg: "#222226",
  mdQuote: "#6e6e76",

  // xterm 177, 114, 247, 215, 81, 115, 210, 75 and 221.
  syntaxKeyword: "#d787ff",
  syntaxString: "#87d787",
  syntaxComment: "#a0a0a8",
  syntaxNumber: "#ffaf5f",
  syntaxFunction: "#5fd7ff",
  syntaxType: "#87d7af",
  syntaxConstant: "#ff8787",
  syntaxTag: "#6fb5ff",
  syntaxAttribute: "#ffd75f",
};

export type PaletteRole = keyof Palette;

/** The CSS custom property of a role: `kindClaude` is `--color-kind-claude`. */
export function cssVariable(role: PaletteRole): string {
  return `--color-${role.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`;
}

/**
 * Sets the palette on `target` (the root element by default), with
 * `overrides` on top of the default one. Returns the palette applied.
 */
export function applyPalette(
  overrides: Partial<Palette> = {},
  target: HTMLElement = document.documentElement,
): Palette {
  const palette = { ...DEFAULT_PALETTE, ...overrides };
  for (const role of Object.keys(palette) as PaletteRole[]) {
    target.style.setProperty(cssVariable(role), palette[role]);
  }
  for (const role of CHANNEL_ROLES) {
    target.style.setProperty(`${cssVariable(role)}-rgb`, channels(palette[role]));
  }
  return palette;
}

/**
 * The roles `styles.css` also needs as channels (`--color-text-rgb`), to
 * draw them at an alpha: the sidebar material comes from the surface, the
 * labels and fills from the text, tints from the accent and the loud
 * states.
 */
export const CHANNEL_ROLES: readonly PaletteRole[] = [
  "surface",
  "text",
  "accent",
  "attention",
  "danger",
];

/** `#rrggbb` as the `r, g, b` that `rgba(var(--x-rgb), 0.5)` takes. */
export function channels(hex: string): string {
  return [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16)).join(", ");
}

/** `colour` drawn at `alpha` over the opaque `background`, as `#rrggbb`. */
export function composite(colour: string, alpha: number, background: string): string {
  const parse = (hex: string) =>
    [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16));
  const fore = parse(colour);
  const back = parse(background);
  return `#${fore
    .map((value, i) => Math.round(value * alpha + (back[i] ?? 0) * (1 - alpha)))
    .map((value) => value.toString(16).padStart(2, "0"))
    .join("")}`;
}

/**
 * How opaque the sidebar material is over what is behind the window, by
 * appearance: `--color-surface` at this alpha. `--color-surface` itself is
 * its opaque fallback, for a window that is not translucent.
 */
export const MATERIAL_ALPHA = { dark: 0.58, light: 0.66 } as const;

/**
 * The tint of the surface over the native material of macOS
 * (`styles/window.css`): nearly none, so that Liquid Glass (macOS 26 and
 * later) or the sidebar material carries the look. Legibility over a bright
 * or busy desktop is then the work of the material, which adapts its tint
 * to what is behind it; it is to be checked on a real Mac.
 */
export const GLASS_TINT_ALPHA = 0.12;

/** Relative luminance of a `#rrggbb` colour, as WCAG defines it. */
export function luminance(hex: string): number {
  const channels = [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16) / 255);
  const [r = 0, g = 0, b = 0] = channels.map((c) =>
    c <= 0.039_28 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The WCAG contrast ratio of two `#rrggbb` colours, from 1 to 21. */
export function contrast(a: string, b: string): number {
  const [light = 0, dark = 0] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

/** The colours icons and marks are drawn in. */
export const ICON_ROLES: readonly PaletteRole[] = [
  "indicator",
  "accent",
  "info",
  "success",
  "danger",
  "warning",
  "attention",
  "muted",
  "kindClaude",
  "kindShell",
  "kindBackground",
];

/** The backgrounds icons are drawn on. */
export const ICON_BACKGROUNDS: readonly PaletteRole[] = [
  "surface",
  "selected",
  "hover",
  "bg",
  "attentionBg",
];

/** The colours text of the preview is drawn in: code, Markdown, diffs. */
export const CODE_TEXT_ROLES: readonly PaletteRole[] = [
  "text",
  "textMuted",
  "accent",
  "mdHeading",
  "mdCode",
  "syntaxKeyword",
  "syntaxString",
  "syntaxComment",
  "syntaxNumber",
  "syntaxFunction",
  "syntaxType",
  "syntaxConstant",
  "syntaxTag",
  "syntaxAttribute",
  "diffAdd",
  "diffRemove",
];

/** The backgrounds that text is drawn on. */
export const CODE_BACKGROUNDS: readonly PaletteRole[] = [
  "bg",
  "surface",
  "surfaceRaised",
  "mdCodeBg",
  "lineHighlight",
  "findMatch",
  "findMatchActive",
  "flash",
  "diffAddBg",
  "diffDelBg",
];

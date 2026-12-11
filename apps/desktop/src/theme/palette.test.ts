import { describe, expect, it } from "vitest";

import { paletteOf } from "../config/apply";
import type { ConfigView } from "../lib/ipc";
import contract from "../lib/ipc.contract.json";
import darkTheme from "../../../../crates/termx-config/src/themes/termx-dark.toml?raw";
import lightTheme from "../../../../crates/termx-config/src/themes/termx-light.toml?raw";
import styles from "../styles.css?raw";
import dialogStyles from "../styles/dialogs.css?raw";
import { DEFAULT_TERMINAL_THEME } from "../terminal/config";
import {
  applyPalette,
  CHANNEL_ROLES,
  channels,
  CODE_BACKGROUNDS,
  composite,
  CODE_TEXT_ROLES,
  contrast,
  cssVariable,
  DEFAULT_PALETTE,
  ICON_BACKGROUNDS,
  ICON_ROLES,
  MATERIAL_ALPHA,
  GLASS_TINT_ALPHA,
  type Palette,
  type PaletteRole,
} from "./palette";

const ROLES = Object.keys(DEFAULT_PALETTE) as PaletteRole[];

/**
 * A built-in theme of `config.toml`, from its file: the `[ui]` colours, by
 * role. The contract only carries the theme in effect.
 */
const builtIn = (name: "dark" | "light"): Palette => {
  const source = name === "dark" ? darkTheme : lightTheme;
  const ui = source.slice(source.indexOf("[ui]"), source.indexOf("[terminal]"));
  const palette = { ...DEFAULT_PALETTE };
  for (const [, key = "", value = ""] of ui.matchAll(/^(\w+) = "(#[0-9a-f]{6})"$/gm)) {
    const role = key.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());
    expect(role in palette, role).toBe(true);
    palette[role as PaletteRole] = value;
  }
  return palette;
};

/** How far a colour is from grey: the spread of its channels, 0 to 255. */
const chroma = (hex: string) => {
  const values = channels(hex).split(", ").map(Number);
  return Math.max(...values) - Math.min(...values);
};

describe("the palette", () => {
  it("is the built-in termx-dark theme of config.toml", () => {
    expect(builtIn("dark")).toEqual(DEFAULT_PALETTE);
    expect(paletteOf((contract.config as unknown as ConfigView).effective.themes.dark)).toEqual(
      DEFAULT_PALETTE,
    );
  });

  it("is what styles.css paints with, role for role", () => {
    for (const role of ROLES) {
      expect(styles, `${cssVariable(role)} in styles.css`).toContain(
        `${cssVariable(role)}: ${DEFAULT_PALETTE[role]};`,
      );
    }
  });

  it("gives styles.css the channels of the roles it draws at an alpha", () => {
    for (const role of CHANNEL_ROLES) {
      expect(styles).toContain(`${cssVariable(role)}-rgb: ${channels(DEFAULT_PALETTE[role])};`);
    }
  });

  it("is opaque: every colour is #rrggbb", () => {
    for (const role of ROLES) expect(DEFAULT_PALETTE[role], role).toMatch(/^#[0-9a-f]{6}$/);
  });

  it.each(ICON_BACKGROUNDS)("draws every icon at 3:1 or more against --color-%s", (background) => {
    for (const role of ICON_ROLES) {
      expect(
        contrast(DEFAULT_PALETTE[role], DEFAULT_PALETTE[background]),
        `${role} on ${background}`,
      ).toBeGreaterThanOrEqual(3);
    }
  });

  it.each(["surface", "selected", "hover", "surfaceRaised", "attentionBg"] as const)(
    "draws text at 4.5:1 or more against --color-%s",
    (background) => {
      for (const role of ["text", "textMuted"] as const) {
        expect(
          contrast(DEFAULT_PALETTE[role], DEFAULT_PALETTE[background]),
          `${role} on ${background}`,
        ).toBeGreaterThanOrEqual(4.5);
      }
    },
  );

  it.each(CODE_BACKGROUNDS)(
    "draws code, Markdown and diffs at 4.5:1 or more against --color-%s",
    (background) => {
      for (const role of CODE_TEXT_ROLES) {
        expect(
          contrast(DEFAULT_PALETTE[role], DEFAULT_PALETTE[background]),
          `${role} on ${background}`,
        ).toBeGreaterThanOrEqual(4.5);
      }
    },
  );

  it.each(["dark", "light"] as const)(
    "keeps code, Markdown and diffs readable in the built-in %s theme of config.toml",
    (name) => {
      const palette = builtIn(name);
      for (const background of CODE_BACKGROUNDS) {
        for (const role of CODE_TEXT_ROLES) {
          expect(
            contrast(palette[role], palette[background]),
            `${role} on ${background}`,
          ).toBeGreaterThanOrEqual(4.5);
        }
      }
      expect(contrast(palette.diffAdd, palette.diffAddBg)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(palette.diffRemove, palette.diffDelBg)).toBeGreaterThanOrEqual(4.5);
    },
  );

  it("marks added and removed lines at 3:1 or more on their backgrounds", () => {
    expect(contrast(DEFAULT_PALETTE.diffAdd, DEFAULT_PALETTE.diffAddBg)).toBeGreaterThanOrEqual(3);
    expect(contrast(DEFAULT_PALETTE.diffRemove, DEFAULT_PALETTE.diffDelBg)).toBeGreaterThanOrEqual(
      3,
    );
    // The active match stands out from the others by an outline as well.
    expect(
      contrast(DEFAULT_PALETTE.warning, DEFAULT_PALETTE.findMatchActive),
    ).toBeGreaterThanOrEqual(3);
    // The bar of a quote is a mark, not text.
    expect(contrast(DEFAULT_PALETTE.mdQuote, DEFAULT_PALETTE.bg)).toBeGreaterThanOrEqual(3);
  });

  it.each(["dark", "light"] as const)(
    "keeps diffs green and red in the built-in %s theme, whatever the accent",
    (name) => {
      const palette = builtIn(name);
      const [addR = 0, addG = 0] = channels(palette.diffAdd).split(", ").map(Number);
      const [delR = 0, delG = 0] = channels(palette.diffRemove).split(", ").map(Number);
      expect(addG, "added is green").toBeGreaterThan(addR);
      expect(delR, "removed is red").toBeGreaterThan(delG);
      expect(palette.diffAdd).not.toBe(palette.accent);
      // The backgrounds keep the same meaning: a green and a red tint.
      const [bgAddR = 0, bgAddG = 0] = channels(palette.diffAddBg).split(", ").map(Number);
      const [bgDelR = 0, bgDelG = 0] = channels(palette.diffDelBg).split(", ").map(Number);
      expect(bgAddG).toBeGreaterThan(bgAddR);
      expect(bgDelR).toBeGreaterThan(bgDelG);
    },
  );

  it.each([
    ["dark", undefined],
    ["light", "#000000"],
  ] as const)(
    "rings a focused filled button at 3:1 or more against it and around it, %s",
    (name, ring) => {
      const palette = builtIn(name);
      const colour = ring ?? palette.text;
      expect(styles).toContain(
        ring ? `--focus-ring-on-fill: ${ring};` : "--focus-ring-on-fill: var(--color-text);",
      );
      for (const role of ["accentStrong", "dangerStrong", "surfaceRaised", "bg"] as const) {
        expect(contrast(colour, palette[role]), role).toBeGreaterThanOrEqual(3);
      }
    },
  );

  it.each(["dark", "light"] as const)(
    "rings what has the focus with a soft accent halo at 3:1 or more, %s",
    (name) => {
      const palette = builtIn(name);
      const alpha = Number(/--focus-ring-alpha: ([\d.]+);/.exec(styles)?.[1]);
      expect(alpha).toBeGreaterThan(0);
      expect(styles).toContain(
        "--focus-ring: rgba(var(--color-accent-rgb), var(--focus-ring-alpha));",
      );
      expect(styles).toContain("--focus-ring-width: 3px;");
      // Drawn over the surfaces of the window, of a panel and of a dialog.
      for (const role of ["bg", "surface", "surfaceRaised", "hover"] as const) {
        const ring = composite(palette.accent, alpha, palette[role]);
        expect(contrast(ring, palette[role]), role).toBeGreaterThanOrEqual(3);
      }
    },
  );

  /** The background of an inset group of the settings, in `name`. */
  const groupOf = (name: "dark" | "light", palette: Palette): string => {
    if (name === "light") {
      expect(dialogStyles).toContain("--group-bg: #ffffff;");
      return "#ffffff";
    }
    expect(dialogStyles).toContain("--group-bg: rgba(var(--color-text-rgb), 0.045);");
    return composite(palette.text, 0.045, palette.surfaceRaised);
  };

  it.each(["dark", "light"] as const)(
    "draws a switch at 3:1 or more, track on its group and knob on its track, %s",
    (name) => {
      const palette = builtIn(name);
      const group = groupOf(name, palette);
      expect(dialogStyles).toContain("--switch-off: var(--color-indicator);");
      expect(dialogStyles).toContain(
        "--switch-on: color-mix(in srgb, var(--color-accent) 85%, var(--color-accent-strong));",
      );
      expect(dialogStyles).toContain("--switch-knob: #ffffff;");
      const on = composite(palette.accent, 0.85, palette.accentStrong);
      const off = palette.indicator;
      for (const [state, track] of [
        ["on", on],
        ["off", off],
      ] as const) {
        expect(contrast(track, group), `${state} track`).toBeGreaterThanOrEqual(3);
        expect(contrast("#ffffff", track), `${state} knob`).toBeGreaterThanOrEqual(3);
      }
    },
  );

  it.each(["dark", "light"] as const)(
    "keeps the halo off accent fills: outside them with a gap, or the ring of a fill, %s",
    (name) => {
      const palette = builtIn(name);
      const alpha = Number(/--focus-ring-alpha: ([\d.]+);/.exec(styles)?.[1]);
      // Where the halo falls instead: on the group around the control.
      const group = groupOf(name, palette);
      expect(contrast(composite(palette.accent, alpha, group), group)).toBeGreaterThanOrEqual(3);
      const offset = (selector: string) => {
        const rule = new RegExp(
          `${selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")} \\{([^}]*)\\}`,
        ).exec(dialogStyles)?.[1];
        return Number(/outline-offset: (-?\d+)px/.exec(rule ?? "")?.[1]);
      };
      expect(offset(".switch:focus-visible")).toBeGreaterThanOrEqual(2);
      expect(offset(".theme-option input:focus-visible + .theme-tile")).toBeGreaterThanOrEqual(2);
      expect(dialogStyles).not.toContain(".theme-option:focus-within");
      // The chosen section is an accent pill: the ring of a fill, inside it.
      expect(dialogStyles).toMatch(
        /\.settings-nav-item:focus-visible \{\s*outline: 2px solid var\(--focus-ring-on-fill\);/,
      );
    },
  );

  it.each(["dark", "light"] as const)(
    "writes a missing key binding at 4.5:1 or more on its group, %s",
    (name) => {
      const palette = builtIn(name);
      expect(dialogStyles).toMatch(/\.binding-chord\[data-none\] \{\s*color: var\(--label-2\);/);
      expect(contrast(palette.textMuted, groupOf(name, palette))).toBeGreaterThanOrEqual(4.5);
    },
  );

  it("tells added from removed lines without their marks", () => {
    expect(DEFAULT_PALETTE.diffAddBg).not.toBe(DEFAULT_PALETTE.diffDelBg);
  });

  it("keeps the text of the loud states and of the buttons readable", () => {
    expect(contrast(DEFAULT_PALETTE.attentionText, DEFAULT_PALETTE.attention)).toBeGreaterThan(4.5);
    expect(contrast("#ffffff", DEFAULT_PALETTE.accentStrong)).toBeGreaterThan(4.5);
    expect(contrast("#ffffff", DEFAULT_PALETTE.dangerStrong)).toBeGreaterThan(4.5);
    expect(contrast(DEFAULT_PALETTE.warningText, DEFAULT_PALETTE.warningBg)).toBeGreaterThan(4.5);
    expect(contrast(DEFAULT_PALETTE.dangerText, DEFAULT_PALETTE.dangerBg)).toBeGreaterThan(4.5);
    expect(contrast(DEFAULT_PALETTE.text, DEFAULT_PALETTE.infoBg)).toBeGreaterThan(4.5);
  });

  it.each(["dark", "light"] as const)(
    "has one accent in the built-in %s theme: amber needs the user, red failed, the rest is grey",
    (name) => {
      const palette = builtIn(name);
      // Working and done are the accent.
      expect(palette.info).toBe(palette.accent);
      expect(palette.success).toBe(palette.accent);
      expect(new Set([palette.accent, palette.attention, palette.danger]).size).toBe(3);
      // Kinds are told apart by their shape; marks without meaning are grey.
      for (const role of [
        "kindClaude",
        "kindShell",
        "kindBackground",
        "indicator",
        "muted",
      ] as const) {
        expect(chroma(palette[role]), role).toBeLessThanOrEqual(12);
      }
      for (const role of [
        "bg",
        "surface",
        "surfaceRaised",
        "hover",
        "text",
        "textMuted",
      ] as const) {
        expect(chroma(palette[role]), role).toBeLessThanOrEqual(12);
      }
    },
  );

  it.each(["dark", "light"] as const)(
    "keeps the labels at 4.5:1 on the light tint over the native material of macOS, %s",
    (name) => {
      const palette = builtIn(name);
      // Over the colour of the window, which is what the glass shows over
      // the window itself. Over a bright or busy desktop, legibility is the
      // work of the native material, which adapts its tint to what is behind
      // it: that is checked on a real Mac (docs/window-appearance.md).
      const material = composite(palette.surface, GLASS_TINT_ALPHA, palette.bg);
      expect(contrast(palette.text, material)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(palette.textMuted, material)).toBeGreaterThanOrEqual(4.5);
      // The secondary label on glass: the text at 62% (styles/window.css).
      const secondary = composite(palette.text, 0.62, material);
      expect(contrast(secondary, material)).toBeGreaterThanOrEqual(4.5);
    },
  );

  it.each(["dark", "light"] as const)(
    "keeps the secondary label at 4.5:1 on the sidebar material and its fallback, %s",
    (name) => {
      const palette = builtIn(name);
      const alpha = MATERIAL_ALPHA[name];
      // The material is the surface at an alpha, over the content of the
      // window or, translucent, over the desktop: as dark as it gets in the
      // dark appearance, as light in the light one.
      const backdrops = [palette.bg, name === "dark" ? "#000000" : "#ffffff"];
      for (const backdrop of backdrops) {
        const material = composite(palette.surface, alpha, backdrop);
        expect(
          contrast(palette.textMuted, material),
          `on the material over ${backdrop}`,
        ).toBeGreaterThanOrEqual(4.5);
        expect(contrast(palette.text, material), `text over ${backdrop}`).toBeGreaterThanOrEqual(
          4.5,
        );
      }
      expect(
        contrast(palette.textMuted, palette.surface),
        "on the fallback",
      ).toBeGreaterThanOrEqual(4.5);
    },
  );

  it("is shared with the terminal where the two overlap: the background and the text", () => {
    expect(DEFAULT_TERMINAL_THEME.background).toBe(DEFAULT_PALETTE.bg);
    expect(DEFAULT_TERMINAL_THEME.foreground).toBe(DEFAULT_PALETTE.text);
    expect(DEFAULT_TERMINAL_THEME.cursor).toBe(DEFAULT_PALETTE.text);
  });

  it("can be overridden at run time, role by role", () => {
    const root = document.createElement("div");

    const applied = applyPalette({ accent: "#123456" }, root);

    expect(applied.accent).toBe("#123456");
    expect(root.style.getPropertyValue("--color-accent")).toBe("#123456");
    expect(root.style.getPropertyValue("--color-kind-claude")).toBe(DEFAULT_PALETTE.kindClaude);
    expect(root.style.getPropertyValue("--color-accent-rgb")).toBe("18, 52, 86");
  });
});

import { describe, expect, it } from "vitest";

import darkTheme from "../../../../crates/termx-config/src/themes/termx-dark.toml?raw";
import lightTheme from "../../../../crates/termx-config/src/themes/termx-light.toml?raw";
import glyphStyles from "../styles/glyphs.css?raw";
import styles from "../styles.css?raw";
import { contrast, DEFAULT_PALETTE, type Palette, type PaletteRole } from "../theme/palette";
import { STATUS_TEXT } from "./statusText";

/** A built-in theme of `config.toml`, from its file: the `[ui]` colours, by role. */
function builtIn(source: string): Palette {
  const ui = source.slice(source.indexOf("[ui]"), source.indexOf("[terminal]"));
  const palette = { ...DEFAULT_PALETTE };
  for (const [, key = "", value = ""] of ui.matchAll(/^(\w+) = "(#[0-9a-f]{6})"$/gm)) {
    const role = key.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());
    palette[role as PaletteRole] = value;
  }
  return palette;
}

const THEMES = { dark: builtIn(darkTheme), light: builtIn(lightTheme) };

/** `--color-kind-claude` → `kindClaude`. */
const roleOf = (variable: string) =>
  variable
    .replace(/^--color-/, "")
    .replace(/-([a-z])/g, (_, c: string) => c.toUpperCase()) as PaletteRole;

/** The colour role of the first declaration `property` in the rule for `selector`. */
function declared(css: string, selector: string, property: string): PaletteRole {
  const at = css.indexOf(`${selector} {`);
  expect(at, selector).toBeGreaterThanOrEqual(0);
  const rule = css.slice(at, css.indexOf("}", at));
  const value = new RegExp(`${property}: var\\((--color-[a-z-]+)\\);`).exec(rule)?.[1];
  expect(value, `${selector} { ${property} } is an opaque palette role`).toBeDefined();
  return roleOf(value ?? "");
}

/** The colour role of each tone a glyph is drawn in (`.icon[data-tone]`). */
function toneRoles(): PaletteRole[] {
  const tones = new Set(Object.values(STATUS_TEXT).map((text) => text.tone));
  return [...tones].map((tone) =>
    declared(`${styles}\n${glyphStyles}`, `.icon[data-tone="${tone}"]`, "color"),
  );
}

/** The backgrounds of a row of the sidebar: at rest, hovered, selected, waiting. */
const ROW_BACKGROUNDS: PaletteRole[] = ["surface", "bg", "hover", "selected", "attentionBg"];

describe("the colours of the glyphs", () => {
  it("are opaque: nothing is faded, so what is measured is what is seen", () => {
    // The only opacity is that of the cross-fade, which ends at 1.
    const fades = [...glyphStyles.matchAll(/opacity: ([\d.]+)/g)].map((match) => match[1]);
    expect(fades).toEqual(["0", "0"]);
    expect(glyphStyles).not.toMatch(/rgba\(|--fill-|--label-/);
  });

  it.each(Object.keys(THEMES) as (keyof typeof THEMES)[])(
    "keep 3:1 or more on every row of the sidebar in the built-in %s theme",
    (name) => {
      const palette = THEMES[name];
      const quiet = [
        declared(glyphStyles, ".glyph-track", "stroke"),
        declared(glyphStyles, ".glyph-ring-track", "stroke"),
        declared(glyphStyles, ".session-glyph[data-stale] .icon", "color"),
      ];
      for (const role of [...quiet, ...toneRoles()]) {
        for (const background of ROW_BACKGROUNDS) {
          expect(
            contrast(palette[role], palette[background]),
            `${role} ${palette[role]} on ${background} ${palette[background]}`,
          ).toBeGreaterThanOrEqual(3);
        }
      }
    },
  );
});

import { describe, expect, it, vi } from "vitest";

import fontFaces from "./fonts.css?raw";
import styles from "../styles.css?raw";
import {
  BUNDLED_MONO_FONT,
  BUNDLED_UI_FONT,
  loadFonts,
  terminalFontStack,
  uiFontStack,
} from "./fonts";

describe("the fonts", () => {
  it("are the system ones on macOS and the bundled ones elsewhere", () => {
    expect(uiFontStack("macos")).toMatch(/^-apple-system/);
    expect(terminalFontStack("macos")).toMatch(/^ui-monospace/);
    for (const platform of ["windows", "linux"] as const) {
      expect(uiFontStack(platform)).toMatch(new RegExp(`^"${BUNDLED_UI_FONT}"`));
      expect(terminalFontStack(platform)).toMatch(new RegExp(`^"${BUNDLED_MONO_FONT}"`));
    }
  });

  it("are what styles.css draws the window with", () => {
    expect(styles).toContain(`--font-ui: ${uiFontStack("linux")};`);
    expect(styles).toContain(`--font-ui: ${uiFontStack("macos")};`);
  });

  it("are bundled for latin and latin-ext, under names of their own", () => {
    expect(fontFaces.match(new RegExp(`font-family: "${BUNDLED_UI_FONT}";`, "g"))).toHaveLength(2);
    // JetBrains Mono also has its box drawing, blocks and arrows.
    expect(fontFaces.match(new RegExp(`font-family: "${BUNDLED_MONO_FONT}";`, "g"))).toHaveLength(
      3,
    );
    expect(fontFaces).toContain("unicode-range: U+2190-21FF, U+2500-259F;");
    expect(fontFaces).toContain("inter-latin-ext-wght-normal.woff2");
    expect(fontFaces).toContain("jetbrains-mono-latin-ext-wght-normal.woff2");
  });

  it("loads the bundled fonts before the terminals open, except on macOS", async () => {
    const load = vi.fn(() => Promise.resolve([]));

    await loadFonts("macos", { fonts: { load } });
    expect(load).not.toHaveBeenCalled();

    await loadFonts("linux", { fonts: { load } });
    expect(load).toHaveBeenCalledWith(`400 14px "${BUNDLED_MONO_FONT}"`, undefined);
    expect(load).toHaveBeenCalledWith(`700 14px "${BUNDLED_MONO_FONT}"`, undefined);
    expect(load).toHaveBeenCalledWith(`400 13px "${BUNDLED_UI_FONT}"`, undefined);
    expect(load).toHaveBeenCalledWith(
      `400 14px "${BUNDLED_MONO_FONT}"`,
      "\u2500\u2502\u250c\u2588",
    );
  });

  it("never holds the window back: a failed or slow font is given up", async () => {
    await expect(
      loadFonts("windows", { fonts: { load: () => Promise.reject(new Error("no")) } }),
    ).resolves.toBeUndefined();

    vi.useFakeTimers();
    try {
      const pending = loadFonts("linux", {
        timeoutMs: 50,
        fonts: { load: () => new Promise<FontFace[]>(() => undefined) },
      });
      await vi.advanceTimersByTimeAsync(60);
      await expect(pending).resolves.toBeUndefined();
    } finally {
      vi.useRealTimers();
    }
  });
});

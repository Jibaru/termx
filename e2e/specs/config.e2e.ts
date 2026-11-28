import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { configDir } from "../src/app.ts";
import { useApp } from "../src/fixture.ts";
import { waitFor } from "../src/wait.ts";

/** What the window applied: the colours of the page and the terminal on screen. */
interface Applied {
  bg: string;
  appearance: string | undefined;
  fontSize: number | undefined;
  terminalBackground: string | undefined;
  banner: string | null;
}

/** Runs in the page: see `apps/desktop/src/test/e2eHook.ts`. */
const READ_APPLIED = `
  const hook = window.__TERMX_E2E__;
  const root = document.documentElement;
  const store = hook && hook !== true ? hook.store : null;
  const active = store ? store.getSnapshot().activeKey : null;
  const controller = store && active !== null ? store.get(active) : undefined;
  const options = controller ? controller.terminal.options : undefined;
  const banner = document.querySelector('[data-testid="config-banner"]');
  return {
    bg: root.style.getPropertyValue("--color-bg"),
    appearance: root.dataset.appearance,
    fontSize: options ? options.fontSize : undefined,
    terminalBackground: options && options.theme ? options.theme.background : undefined,
    banner: banner ? banner.textContent : null,
  };
`;

const LIGHT_BG = "#ffffff";
const DARK_BG = "#0a0a0a";

describe("the configuration file", () => {
  const fixture = useApp("config", {
    config: '# Written before termx starts.\ntheme = "termx-light"\n\n[font]\nsize = 17\n',
  });

  const applied = () => fixture.app.driver.execute<Applied>(READ_APPLIED);
  const file = () => join(configDir(fixture.app.home), "config.toml");
  const waitForApplied = (what: string, done: (state: Applied) => boolean) =>
    waitFor(
      async () => {
        const state = await applied();
        return done(state) ? state : undefined;
      },
      { what, describe: applied },
    );

  it("is applied when termx starts", async () => {
    const state = await waitForApplied(
      "the light theme and the font size of the file",
      (current) => current.bg === LIGHT_BG && current.fontSize === 17,
    );
    expect(state.appearance).toBe("light");
    expect(state.terminalBackground).toBe(LIGHT_BG);
    expect(state.banner).toBeNull();
  });

  it("is applied again when it is edited while termx runs", async () => {
    writeFileSync(file(), 'theme = "termx-dark"\n\n[font]\nsize = 12\n');
    const state = await waitForApplied(
      "the dark theme and the new font size",
      (current) => current.bg === DARK_BG && current.fontSize === 12,
    );
    expect(state.terminalBackground).toBe(DARK_BG);
    // The terminal is the same one, still at its prompt.
    const { terminal } = fixture;
    const token = terminal.token();
    await terminal.submit(`echo ${token}`);
    await terminal.waitForExactLine(token);
  });

  it("keeps the previous settings and says why when it becomes invalid", async () => {
    writeFileSync(file(), 'theme = "termx-light"\n\n[font]\nsize = "big"\n');
    const state = await waitForApplied(
      "the banner of the error",
      (current) => current.banner !== null,
    );
    expect(state.banner).toContain("termx keeps the previous settings");
    expect(state.banner).toContain("config.toml:4:8: font.size");
    // Nothing of the invalid file was applied, not even its valid theme.
    expect(state.bg).toBe(DARK_BG);
    expect(state.fontSize).toBe(12);
    // And termx did not touch the file.
    expect(readFileSync(file(), "utf8")).toContain('size = "big"');

    writeFileSync(file(), "[font]\nsize = 15\n");
    await waitForApplied(
      "the banner to go once the file is fixed",
      (current) => current.banner === null && current.fontSize === 15,
    );
  });
});

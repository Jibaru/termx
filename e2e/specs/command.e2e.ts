import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { configDir } from "../src/app.ts";
import { useApp } from "../src/fixture.ts";
import { Sidebar } from "../src/sidebar.ts";
import { waitFor } from "../src/wait.ts";

/**
 * The `termx` command, end to end: the plugin is installed into the empty
 * home directory of the run, and its `bin/termx` runs in a terminal of
 * termx, which talks to the window it runs in over the socket. The real
 * Claude Code is never run.
 */
describe("the termx command", () => {
  const fixture = useApp("command");

  /** Invokes a command of the application from the page, and waits for it. */
  async function invoke(command: string): Promise<unknown> {
    const { driver } = fixture.app;
    const key = `__termxE2e_${command}`;
    await driver.execute(
      `const [command, key] = arguments;
       window[key] = undefined;
       window.__TAURI_INTERNALS__.invoke(command).then(
         (value) => { window[key] = { ok: true, value: value ?? null }; },
         (error) => { window[key] = { ok: false, error }; },
       );`,
      command,
      key,
    );
    const result = await waitFor(
      () =>
        driver.execute<{ ok: boolean; value?: unknown; error?: unknown } | null>(
          `return window[arguments[0]] ?? null;`,
          key,
        ),
      { what: `${command} to answer` },
    );
    if (!result.ok) throw new Error(`${command} failed: ${JSON.stringify(result.error)}`);
    return result.value;
  }

  let termx = "";

  it("is installed with the plugin, in its bin folder", async () => {
    await invoke("install_claude_integration");

    const bin = join(fixture.app.home, "termx-state", "claude-plugin", "termx", "bin");
    termx = join(bin, process.platform === "win32" ? "termx.cmd" : "termx");
    expect(existsSync(termx), termx).toBe(true);
    expect(existsSync(join(bin, "..", ".mcp.json"))).toBe(true);
    expect(existsSync(join(bin, "..", "skills", "termx-config", "SKILL.md"))).toBe(true);
  });

  it("answers from inside termx", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");
    const { terminal } = fixture;

    await terminal.submit(`"${termx}" --version`);

    await terminal.waitForLine("the version of termx", (line) => /^termx \d+\.\d+\.\d+/.test(line));
  });

  /** What the window applied, as `config.e2e.ts` reads it. */
  const applied = () =>
    fixture.app.driver.execute<{ bg: string; fontSize: number | undefined }>(`
      const hook = window.__TERMX_E2E__;
      const store = hook && hook !== true ? hook.store : null;
      const active = store ? store.getSnapshot().activeKey : null;
      const controller = store && active !== null ? store.get(active) : undefined;
      return {
        bg: document.documentElement.style.getPropertyValue("--color-bg"),
        fontSize: controller ? controller.terminal.options.fontSize : undefined,
      };
    `);
  const waitForApplied = (
    what: string,
    done: (state: { bg: string; fontSize: number | undefined }) => boolean,
  ) =>
    waitFor(
      async () => {
        const state = await applied();
        return done(state) ? state : undefined;
      },
      { what, describe: applied },
    );

  it("changes the font of the terminal", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");
    const { terminal } = fixture;

    await terminal.submit(`"${termx}" config set font.size 16`);

    await waitForApplied("the font size the command set", (state) => state.fontSize === 16);
    await terminal.waitForLine("the change it made", (line) => line.includes("font.size:"));
  });

  it("changes the theme", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");

    await fixture.terminal.submit(`"${termx}" theme set termx-light`);

    await waitForApplied("the light theme", (state) => state.bg === "#ffffff");
  });

  it("is refused a setting that runs a program, and says to change it in Settings", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");
    const { terminal } = fixture;

    await terminal.submit(`"${termx}" config set shell.program /bin/sh`);

    await terminal.waitForLine("the refusal", (line) =>
      line.startsWith("termx: nothing was changed: only you"),
    );
    const file = join(configDir(fixture.app.home), "config.toml");
    expect(readFileSync(file, "utf8")).not.toContain("/bin/sh");
    await terminal.waitForPrompt();
  });

  it("opens a file in the preview at its line", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");
    const { terminal, app } = fixture;
    const token = terminal.token();
    const file = join(app.home, `notes-${token}.txt`);
    writeFileSync(file, `first ${token}\nsecond\nthird ${token}\nfourth\n`);

    await terminal.submit(`"${termx}" open "${file}:3"`);

    const target = await waitFor(
      () =>
        app.driver.execute<{ line: string | null; text: string } | null>(
          `const view = document.querySelector('[data-testid="code-view"]');
           const target = view && view.querySelector('[data-target]');
           return view && target ? { line: target.getAttribute("data-line"), text: target.textContent } : null;`,
        ),
      {
        what: "the preview of the file, at line 3",
        describe: () =>
          app.driver.execute<string | null>(
            `const pane = document.querySelector('[data-testid="preview-pane"]'); return pane ? pane.textContent : null;`,
          ),
      },
    );
    expect(target.line).toBe("3");
    expect(target.text).toContain(`third ${token}`);
  });

  it("opens a session that the sidebar shows", async () => {
    expect(termx, "the plugin was not installed: see the test above").not.toBe("");
    const { terminal } = fixture;
    const sidebar = new Sidebar(fixture.app.driver);
    await sidebar.waitForRows("the first session", (rows) => rows.length === 1);
    const name = terminal.token();

    // Last: the new session takes the focused pane.
    await terminal.submit(`"${termx}" session new --kind shell --name ${name}`);

    const rows = await sidebar.waitForRows(
      "the session the command opened",
      (rows) => rows.length === 2 && rows.some((row) => row.title === name && row.active),
    );
    expect(rows.find((row) => row.title === name)?.status).not.toBe("exited");
  });
});

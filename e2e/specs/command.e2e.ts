import { existsSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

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

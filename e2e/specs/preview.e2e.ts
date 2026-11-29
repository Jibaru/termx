import { execFileSync } from "node:child_process";
import { appendFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { createHome, type LaunchOptions, removeHome } from "../src/app.ts";
import { useApp } from "../src/fixture.ts";
import type { Terminal } from "../src/terminal.ts";
import { waitFor } from "../src/wait.ts";
import type { WebDriver } from "../src/webdriver.ts";

/** Cmd+click on macOS, Ctrl+click elsewhere, as termx opens a link. */
const PREVIEW = process.platform === "darwin" ? { meta: true } : { ctrl: true };

/** A Git repository in the home directory of the run: one file committed, then changed. */
function makeRepository(home: string): void {
  writeFileSync(join(home, ".gitignore"), "*\n!.gitignore\n!tracked.txt\n");
  writeFileSync(join(home, "tracked.txt"), "one\ntwo\nthree\n");
  const git = (...args: string[]) =>
    execFileSync(
      "git",
      ["-c", "user.name=termx e2e", "-c", "user.email=e2e@termx.invalid", ...args],
      {
        cwd: home,
        // Neither the configuration of the machine nor that of the user.
        env: {
          ...process.env,
          HOME: home,
          GIT_CONFIG_NOSYSTEM: "1",
          GIT_CONFIG_GLOBAL: join(home, ".gitconfig"),
        },
        stdio: "ignore",
      },
    );
  git("init", "-q");
  git("add", ".gitignore", "tracked.txt");
  git("commit", "-q", "-m", "first");
  writeFileSync(join(home, "tracked.txt"), "one\nTWO\nthree\n");
}

/** The text of what matches `selector` in the page, or `null` while nothing does. */
function textOf(driver: WebDriver, selector: string): Promise<string | null> {
  return driver.execute<string | null>(
    `const element = document.querySelector(arguments[0]);
     return element ? element.textContent : null;`,
    selector,
  );
}

/**
 * Points at `text` on screen until xterm.js shows it as a link: it asks for
 * the links of a row as the pointer moves onto it, and the Rust side is
 * asked whether the path exists. The pointer goes back and forth between
 * two characters so that each check moves it.
 */
async function hoverLink(terminal: Terminal, text: string): Promise<{ x: number; y: number }> {
  let attempt = 0;
  return waitFor(
    async () => {
      attempt += 1;
      const point = await terminal.pointOf(text, 1 + (attempt % 2));
      if (!point) return null;
      await terminal.mouse("mousemove", point);
      return (await terminal.pointerOnLink()) ? point : null;
    },
    { what: `${text} to be a link`, describe: () => terminal.lines(20) },
  );
}

/** Cmd+click (Ctrl+click) on a link, as a person does. */
async function click(terminal: Terminal, point: { x: number; y: number }): Promise<void> {
  await terminal.mouse("mousedown", point, PREVIEW);
  await terminal.mouse("mouseup", point, PREVIEW);
}

describe("links and the preview", () => {
  const options: LaunchOptions = {};

  beforeAll(async () => {
    options.home = await createHome();
    makeRepository(options.home);
  });

  // Registered before `useApp`: after-hooks run last first, so the home
  // directory goes once the application that runs in it has stopped.
  afterAll(async () => {
    if (options.home !== undefined) await removeHome(options.home);
  });

  const fixture = useApp("preview", options);

  it("opens a path printed in the terminal in the preview, and follows the file", async () => {
    const { app, terminal } = fixture;
    const token = terminal.token("p");
    const name = `${token}.txt`;
    writeFileSync(join(app.home, name), `first ${token}\nsecond line\n`);

    await terminal.submit(`echo ${name}`);
    await terminal.waitForExactLine(name);
    await click(terminal, await hoverLink(terminal, name));

    await waitFor(
      async () =>
        (await textOf(app.driver, '[data-testid="code-view"]'))?.includes(`first ${token}`),
      {
        what: "the file in the preview",
        describe: () => textOf(app.driver, '[data-testid="preview-pane"]'),
      },
    );

    // Changed on disk, as Claude Code would: the preview follows.
    appendFileSync(join(app.home, name), `third ${token}\n`);
    await waitFor(
      async () =>
        (await textOf(app.driver, '[data-testid="code-view"]'))?.includes(`third ${token}`),
      {
        what: "the preview to show the change",
        describe: () => textOf(app.driver, '[data-testid="code-view"]'),
      },
    );
  });

  it("lists the changes of the repository and shows the diff of a file", async () => {
    const { app } = fixture;

    await waitFor(
      () =>
        app.driver.execute<boolean>(
          `const button = document.querySelector('[data-testid="pane-changes"]');
           if (!button) return false;
           button.click();
           return true;`,
        ),
      { what: "the button of the changes of the repository" },
    );
    await waitFor(
      () =>
        app.driver.execute<boolean>(
          `const item = [...document.querySelectorAll(".change-item")]
             .find((each) => each.textContent.includes("tracked.txt"));
           if (!item) return false;
           item.click();
           return true;`,
        ),
      {
        what: "tracked.txt in the changes",
        describe: () => textOf(app.driver, '[data-testid="preview-pane"]'),
      },
    );
    const diff = await waitFor(() => textOf(app.driver, '[data-testid="diff-view"]'), {
      what: "the diff of tracked.txt",
      describe: () => textOf(app.driver, '[data-testid="preview-pane"]'),
    });
    expect(diff).toContain("Removed: two");
    expect(diff).toContain("Added: TWO");
  });

  it("never underlines, nor asks about, a path on another machine", async () => {
    const { app, terminal } = fixture;
    await terminal.recordResolvedCandidates();
    const token = terminal.token("n");
    const name = `${token}.txt`;
    writeFileSync(join(app.home, name), "local\n");

    // Quoted so that bash keeps the backslashes; cmd.exe prints the quotes,
    // which are not part of a path either way.
    await terminal.submit(`echo '\\\\host\\share\\${token}.txt' ${name}`);
    await waitFor(async () => (await terminal.pointOf(` ${name}`)) !== null, {
      what: "the line with both paths",
      describe: () => terminal.lines(20),
    });

    // The local path on the same row is a link: the row was looked at.
    await hoverLink(terminal, ` ${name}`);
    // The network path is not.
    await waitFor(
      async () => {
        const point = await terminal.pointOf("host", 1);
        if (!point) return false;
        await terminal.mouse("mousemove", point);
        return !(await terminal.pointerOnLink());
      },
      { what: "the network path not to be a link" },
    );

    const candidates = await terminal.resolvedCandidates();
    expect(candidates).toContain(name);
    expect(candidates.filter((candidate) => /host|^[\\/]{2}/i.test(candidate))).toEqual([]);
  });
});

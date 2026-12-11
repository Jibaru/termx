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
 *
 * Not before the terminal fits its pane: a test before may have opened the
 * preview pane beside it, and the refit that follows, which can come a
 * second or more later on a busy machine, reflows the rows. xterm.js then
 * drops the link under the pointer, as it should (the text moved), and
 * asks for links again only when the pointer moves, which a test that
 * rests the pointer never does.
 */
async function hoverLink(terminal: Terminal, text: string): Promise<{ x: number; y: number }> {
  await terminal.waitForFit();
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

/**
 * A PDF of one page with a blue square on it, its cross-reference table
 * counted from its bytes: what pdf.js reads without complaint.
 */
function onePagePdf(): Buffer {
  const content = "0 0 1 rg 20 20 160 160 re f";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R /Resources << >> >>",
    `<< /Length ${String(content.length)} >>\nstream\n${content}\nendstream`,
  ];
  let body = "%PDF-1.4\n";
  const offsets: number[] = [];
  objects.forEach((object, index) => {
    offsets.push(body.length);
    body += `${String(index + 1)} 0 obj\n${object}\nendobj\n`;
  });
  const xref = body.length;
  body += `xref\n0 ${String(objects.length + 1)}\n0000000000 65535 f \n`;
  for (const offset of offsets) body += `${String(offset).padStart(10, "0")} 00000 n \n`;
  body += `trailer\n<< /Size ${String(objects.length + 1)} /Root 1 0 R >>\nstartxref\n${String(xref)}\n%%EOF\n`;
  return Buffer.from(body, "latin1");
}

/** The status and kind of the card shown on hover, or `null` while there is none. */
function hoverCard(driver: WebDriver): Promise<{ status: string; kind: string | null } | null> {
  return driver.execute<{ status: string; kind: string | null } | null>(
    `const card = document.querySelector('[data-testid="hover-card"]');
     return card ? { status: card.dataset.status, kind: card.dataset.kind ?? null } : null;`,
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

  it("shows a card when the pointer rests on a path, and closes it when the pointer leaves", async () => {
    const { app, terminal } = fixture;
    const token = terminal.token("h");
    const name = `${token}.ts`;
    writeFileSync(join(app.home, name), `const first = "${token}";\nconst second = 2;\n`);

    await terminal.submit(`echo ${name}`);
    await terminal.waitForExactLine(name);
    const onLink = await hoverLink(terminal, name);

    await waitFor(
      async () => (await textOf(app.driver, '[data-testid="hover-card-code"]'))?.includes(token),
      {
        what: "the first lines of the file in the card",
        describe: () => textOf(app.driver, '[data-testid="hover-card"]'),
      },
    );
    // The terminal keeps the keyboard.
    expect(
      await app.driver.execute<boolean>(
        `return document.activeElement?.classList.contains("xterm-helper-textarea") ?? false;`,
      ),
    ).toBe(true);

    // Off the link, wherever the card is not: at the end of its own row,
    // or else a row below it. Not the row above, which is the command that
    // printed the path, and so another link to it; and in cells rather than
    // pixels, so that the height of the font does not matter.
    const away = await app.driver.execute<{ x: number; y: number } | null>(
      `const [x, y] = [arguments[0], arguments[1]];
       const card = document.querySelector('[data-testid="hover-card"]').getBoundingClientRect();
       const screen = document.querySelector(".xterm-screen").getBoundingClientRect();
       const cell = screen.height / arguments[2];
       const inCard = (p) => p.x >= card.left && p.x <= card.right && p.y >= card.top && p.y <= card.bottom;
       const inScreen = (p) => p.y > screen.top && p.y < screen.bottom;
       return [{ x: screen.right - 2 * cell, y }, { x, y: y + 2 * cell }].find((p) => inScreen(p) && !inCard(p)) ?? null;`,
      onLink.x,
      onLink.y,
      (await terminal.state()).rows,
    );
    expect(away).not.toBeNull();
    if (away) await terminal.mouse("mousemove", away);
    await waitFor(async () => (await hoverCard(app.driver)) === null, {
      what: "the card to close",
      describe: async () => ({
        card: await hoverCard(app.driver),
        away,
        onLink,
        pointerOnLink: await terminal.pointerOnLink(),
        under: await app.driver.execute<string | null>(
          `const e = document.elementFromPoint(arguments[0], arguments[1]);
           return e ? e.tagName + "." + e.className : null;`,
          away?.x ?? 0,
          away?.y ?? 0,
        ),
      }),
    });
  });

  it("draws the first page of a PDF in the card, with pdf.js", async () => {
    const { app, terminal } = fixture;
    const token = terminal.token("d");
    const name = `${token}.pdf`;
    writeFileSync(join(app.home, name), onePagePdf());

    await terminal.submit(`echo ${name}`);
    await terminal.waitForExactLine(name);
    await hoverLink(terminal, name);

    await waitFor(
      async () => {
        const card = await hoverCard(app.driver);
        return card?.status === "ready" && card.kind === "pdf";
      },
      { what: "the card of the PDF", describe: () => hoverCard(app.driver) },
    );
    const page = await waitFor(
      () =>
        app.driver.execute<string | null>(
          `const card = document.querySelector('[data-testid="hover-card"]');
           const image = card?.querySelector(".hover-card-page img");
           if (image) return image.getAttribute("src");
           const quiet = card?.querySelector(".hover-card-quiet");
           return quiet ? "problem: " + quiet.textContent : null;`,
        ),
      {
        what: "the first page, drawn",
        describe: () => textOf(app.driver, '[data-testid="hover-card"]'),
      },
    );
    expect(page).toMatch(/^data:image\/png;base64,/);
    // Drawn in the worker bundled with termx (its .mjs file, served by the
    // packaged application), not by the fallback of pdf.js on the main
    // thread, which loads the worker's code into the page and leaves this.
    expect(await app.driver.execute<string>(`return typeof globalThis.pdfjsWorker;`)).toBe(
      "undefined",
    );
    expect(await textOf(app.driver, '[data-testid="hover-card"]')).toContain("1 page");
  });

  it("lists the changes of the repository and shows the diff of a file", async () => {
    const { app } = fixture;

    await waitFor(
      () =>
        app.driver.execute<boolean>(
          `const button = document.querySelector('[data-testid="toolbar-changes"]');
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

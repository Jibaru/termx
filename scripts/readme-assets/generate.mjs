// Generates the pictures of the README (docs/assets/readme/) from the real
// termx frontend, run in headless Chromium on a made-up workspace
// (demo/fixture.ts) with Tauri's IPC answered by demo/harness.ts. It never
// starts termx, a shell or Claude Code, and reads nothing of your own.
//
//   pnpm readme:assets              everything
//   pnpm readme:assets hero theme   only those (see TARGETS below)
//
// Needs ffmpeg on the PATH, and Chromium for Playwright once:
//   pnpm --filter @termx/readme-assets exec playwright install chromium

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium } from "playwright";

import { startDemoServer } from "./server.mjs";

const OUT = fileURLToPath(new URL("../../docs/assets/readme/", import.meta.url));
const ICON = fileURLToPath(
  new URL("../../apps/desktop/src-tauri/icons/source/icon.svg", import.meta.url),
);

const VIEWPORT = { width: 1440, height: 900 };
/** Stills are taken at twice the size, for screens that have the pixels. */
const SCALE = 2;
/** Width of the GIFs: the 2x frames scaled down, which keeps text smooth. */
const GIF_WIDTH = 1440;
const GIF_FPS = 15;

// --- The page ----------------------------------------------------------------

async function demoPage(browser, url, { previewWidth = 560, theme = "termx-dark" } = {}) {
  const page = await browser.newPage({ viewport: VIEWPORT, deviceScaleFactor: SCALE });
  await page.addInitScript((width) => {
    localStorage.setItem("termx.previewWidth", JSON.stringify(width));
  }, previewWidth);
  page.on("pageerror", (error) => {
    console.error(`page error: ${error.message}`);
  });
  await page.goto(`${url}?theme=${theme}`);
  await page.waitForFunction(() => window.demo?.ready);
  await page.locator(".xterm-rows").first().waitFor();
  // Let the terminals draw and the fonts settle.
  await page.waitForTimeout(1200);
  await installOverlay(page);
  return page;
}

/**
 * A pointer and a key cap drawn over the page, for the recordings: a
 * headless browser draws neither, and a click nobody sees is hard to follow.
 */
async function installOverlay(page) {
  await page.addStyleTag({
    content: `
      #demo-cursor { position: fixed; left: 0; top: 0; z-index: 99999; pointer-events: none;
        width: 22px; height: 22px; transition: transform var(--move, 600ms) cubic-bezier(.4,0,.2,1);
        filter: drop-shadow(0 1px 2px rgba(0,0,0,.6)); }
      #demo-cursor.press { scale: .85; }
      #demo-keys { position: fixed; left: 50%; bottom: 36px; translate: -50% 0; z-index: 99999;
        pointer-events: none; display: flex; gap: 10px; align-items: center; padding: 10px 16px;
        border-radius: 12px; background: rgba(20,20,20,.88); border: 1px solid rgba(255,255,255,.14);
        color: #f5f5f5; font: 600 15px/1 -apple-system, "Segoe UI", sans-serif;
        opacity: 0; transition: opacity 180ms; box-shadow: 0 8px 30px rgba(0,0,0,.45); }
      #demo-keys.show { opacity: 1; }
      #demo-keys kbd { font: 600 15px/1 -apple-system, sans-serif; min-width: 26px; text-align: center;
        padding: 6px 8px; border-radius: 7px; background: #2b2b2b; border: 1px solid #444;
        border-bottom-width: 3px; }
      #demo-keys span { color: #bdbdbd; font-weight: 500; margin-left: 4px; }`,
  });
  await page.evaluate(() => {
    const cursor = document.createElement("div");
    cursor.id = "demo-cursor";
    cursor.innerHTML =
      '<svg viewBox="0 0 22 22" width="22" height="22"><path d="M3 2 L3 18 L7.5 14 L10.5 20.5 L13 19.4 L10 13 L16 13 Z" fill="#fff" stroke="#111" stroke-width="1.3" stroke-linejoin="round"/></svg>';
    cursor.style.transform = "translate(-40px, -40px)";
    document.body.append(cursor);
    const keys = document.createElement("div");
    keys.id = "demo-keys";
    document.body.append(keys);
  });
}

async function hideCursor(page) {
  await page.evaluate(() => {
    document.getElementById("demo-cursor").style.transform = "translate(-40px, -40px)";
  });
}

/** Moves the drawn pointer to the middle of `locator` and clicks it. */
async function click(page, locator, { move = 650, pause = 250, modifiers = [] } = {}) {
  const box = await locator.boundingBox();
  if (!box) throw new Error(`nothing to click: ${String(locator)}`);
  const x = box.x + Math.min(box.width / 2, 120);
  const y = box.y + box.height / 2;
  await page.evaluate(
    ({ x, y, move }) => {
      const cursor = document.getElementById("demo-cursor");
      cursor.style.setProperty("--move", `${String(move)}ms`);
      cursor.style.transform = `translate(${String(x - 3)}px, ${String(y - 2)}px)`;
    },
    { x, y, move },
  );
  await page.waitForTimeout(move + 60);
  await page.evaluate(() => document.getElementById("demo-cursor").classList.add("press"));
  for (const key of modifiers) await page.keyboard.down(key);
  await page.mouse.move(x, y);
  await page.waitForTimeout(modifiers.length > 0 ? 500 : 0);
  await page.mouse.click(x, y);
  for (const key of modifiers) await page.keyboard.up(key);
  await page.waitForTimeout(120);
  await page.evaluate(() => document.getElementById("demo-cursor").classList.remove("press"));
  await page.waitForTimeout(pause);
}

/** Shows keys, with what they do, at the bottom of the page. */
async function showKeys(page, caps, label) {
  await page.evaluate(
    ({ caps, label }) => {
      const keys = document.getElementById("demo-keys");
      keys.innerHTML = `${caps.map((cap) => `<kbd>${cap}</kbd>`).join("")}<span>${label}</span>`;
      keys.classList.add("show");
      clearTimeout(window.__keysTimer);
      window.__keysTimer = setTimeout(() => keys.classList.remove("show"), 1500);
    },
    { caps, label },
  );
}

/** Presses `key` and shows it, with what it does, at the bottom. */
async function press(page, key, caps, label) {
  await showKeys(page, caps, label);
  await page.waitForTimeout(350);
  await page.keyboard.press(key);
}

/** The text `text` where the terminal shows it in a run of its own. */
const terminalText = (page, text) =>
  page
    .locator(".xterm-rows span")
    .filter({ hasText: new RegExp(`^${text}$`) })
    .first();

const row = (page, id) => page.locator(`.session-tree [data-session-id="${id}"]`).first();

// --- Recording ----------------------------------------------------------------

/**
 * Records what `scene` does, from Chromium's own screencast (every frame it
 * paints, at full resolution), into `name`.gif.
 */
async function record(page, name, scene) {
  const dir = mkdtempSync(join(tmpdir(), `termx-readme-${name}-`));
  const frames = [];
  const cdp = await page.context().newCDPSession(page);
  cdp.on("Page.screencastFrame", ({ data, metadata, sessionId }) => {
    const file = join(dir, `${String(frames.length).padStart(5, "0")}.png`);
    writeFileSync(file, Buffer.from(data, "base64"));
    frames.push({ file, at: metadata.timestamp });
    void cdp.send("Page.screencastFrameAck", { sessionId }).catch(() => undefined);
  });
  await cdp.send("Page.startScreencast", {
    format: "png",
    maxWidth: VIEWPORT.width * SCALE,
    maxHeight: VIEWPORT.height * SCALE,
  });
  // Chromium sends a frame only when something changes: start with one.
  await page.waitForTimeout(300);
  await scene();
  const end = Date.now() / 1000;
  await cdp.send("Page.stopScreencast");
  await cdp.detach();

  const list = frames
    .map((frame, i) => {
      const next = frames[i + 1]?.at ?? end;
      return `file '${frame.file}'\nduration ${Math.max(0.001, next - frame.at).toFixed(3)}`;
    })
    .join("\n");
  const last = frames.at(-1);
  writeFileSync(join(dir, "list.txt"), `${list}\nfile '${last.file}'\n`);

  const gif = join(OUT, `${name}.gif`);
  const filters = [
    `fps=${String(GIF_FPS)}`,
    `scale=${String(GIF_WIDTH)}:-1:flags=lanczos`,
    "split[a][b]",
    "[a]palettegen=max_colors=192:stats_mode=diff[p]",
    "[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle",
  ];
  execFileSync(
    "ffmpeg",
    [
      ...["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", join(dir, "list.txt")],
      ...["-vf", `${filters.slice(0, 3).join(",")};${filters.slice(3).join(";")}`],
      ...["-loop", "0", gif],
    ],
    { stdio: "inherit" },
  );
  rmSync(dir, { recursive: true, force: true });
  report(gif);
}

async function still(page, name, options = {}) {
  const file = join(OUT, `${name}.png`);
  await hideCursor(page);
  await page.screenshot({ path: file, ...options });
  report(file);
}

function report(file) {
  const size = statSync(file).size;
  console.log(`${file.replace(OUT, "docs/assets/readme/")}  ${(size / 1024).toFixed(0)} KiB`);
}

// --- What is made ---------------------------------------------------------------

const TARGETS = {
  /** The tour at the top of the README. */
  async hero(browser, url) {
    const page = await demoPage(browser, url);
    await record(page, "hero", async () => {
      await page.waitForTimeout(1600);
      await page.evaluate(() => window.demo.askPermission());
      await page.waitForTimeout(1500);
      await click(page, page.locator("[data-testid='attention-island-button']"));
      await page.waitForTimeout(1600);
      await page.locator("[data-testid='waiting-allow']:not([disabled])").waitFor();
      await click(page, page.locator("[data-testid='waiting-allow']"));
      await page.waitForTimeout(1600);
      await press(page, "Shift+Meta+KeyG", ["⇧", "⌘", "G"], "Changes");
      await page.waitForTimeout(900);
      await page.evaluate(() => window.demo.setAgent("notes", "done"));
      await click(page, page.locator(".change-item").first());
      await page.waitForTimeout(2200);
      await click(page, row(page, "pty"));
      await page.waitForTimeout(2200);
    });
    await page.close();
  },

  /** A session starts to wait, and one click goes to it. */
  async attention(browser, url) {
    const page = await demoPage(browser, url);
    await record(page, "attention", async () => {
      await page.waitForTimeout(1000);
      await page.evaluate(() => window.demo.askPermission());
      await page.waitForTimeout(1400);
      await click(page, page.locator("[data-testid='attention-island-button']"));
      await page.waitForTimeout(1400);
      await page.locator("[data-testid='waiting-allow']:not([disabled])").waitFor();
      await click(page, page.locator("[data-testid='waiting-allow']"));
      await page.waitForTimeout(1400);
      await press(page, "Shift+Meta+KeyA", ["⇧", "⌘", "A"], "Go to the session waiting longest");
      await page.waitForTimeout(1800);
    });
    await page.close();
  },

  /** The changes of a session and the diff of a file. */
  async preview(browser, url) {
    const page = await demoPage(browser, url);
    await record(page, "preview", async () => {
      await page.waitForTimeout(800);
      await showKeys(page, ["⌘", "click"], "Preview a file path");
      await click(page, terminalText(page, "src/pty/reader\\.rs"), { modifiers: ["Meta"] });
      await page.waitForTimeout(1800);
      await press(page, "Shift+Meta+KeyG", ["⇧", "⌘", "G"], "Changes");
      await page.waitForTimeout(1200);
      await click(page, page.locator(".change-item").first());
      await page.waitForTimeout(1800);
      await click(page, page.locator(".preview-pane [aria-label='Show the file']"));
      await page.waitForTimeout(1600);
      await click(page, page.locator(".preview-pane [aria-label='Back']"), { move: 500 });
      await page.waitForTimeout(700);
      await click(page, page.locator(".change-item").nth(1));
      await page.waitForTimeout(1800);
    });
    await page.close();
  },

  /** The settings, and the sessions sidebar on its own. */
  async stills(browser, url) {
    const page = await demoPage(browser, url);
    // Every state of an agent at once: working, waiting for permission or
    // for an answer, done.
    await page.evaluate(() => window.demo.askPermission());
    await page.waitForTimeout(500);
    await still(page, "sidebar", { clip: { x: 0, y: 0, width: 284, height: 700 } });
    await page.keyboard.press("Meta+Comma");
    await page.waitForTimeout(700);
    await hideCursor(page);
    const settings = join(OUT, "settings.png");
    await page.locator(".modal").screenshot({ path: settings });
    report(settings);
    await page.close();
  },

  /** The name of termx with its icon, for a dark and a light page. */
  async banner(browser) {
    const icon = readFileSync(ICON, "utf8").replace(/<!--[\s\S]*?-->/g, "");
    for (const [name, text, muted] of [
      ["banner-dark", "#f5f5f5", "#a3a3a3"],
      ["banner-light", "#171717", "#525252"],
    ]) {
      const page = await browser.newPage({
        viewport: { width: 880, height: 220 },
        deviceScaleFactor: SCALE,
      });
      await page.setContent(`<!doctype html><html><body style="margin:0;background:transparent">
        <div style="display:flex;align-items:center;justify-content:center;gap:28px;height:220px;
          font-family:-apple-system,'SF Pro Display','Segoe UI',Inter,sans-serif">
          <div style="width:168px;height:168px">${icon.replace('width="1024" height="1024"', 'width="168" height="168"')}</div>
          <div>
            <div style="font:700 92px/1 ui-monospace,Menlo,monospace;letter-spacing:-3px;color:${text}">termx</div>
            <div style="margin-top:14px;font-size:25px;font-weight:500;line-height:1.25;color:${muted}">The terminal for running many Claude&nbsp;Code sessions</div>
          </div>
        </div></body></html>`);
      await page.waitForTimeout(200);
      const file = join(OUT, `${name}.png`);
      await page.screenshot({ path: file, omitBackground: true });
      report(file);
      await page.close();
    }
  },
};

const wanted = process.argv.slice(2);
for (const name of wanted) {
  if (!(name in TARGETS))
    throw new Error(`unknown target ${name}: ${Object.keys(TARGETS).join(", ")}`);
}
mkdirSync(OUT, { recursive: true });
const server = await startDemoServer();
const browser = await chromium.launch();
try {
  for (const [name, make] of Object.entries(TARGETS)) {
    if (wanted.length === 0 || wanted.includes(name)) await make(browser, server.url);
  }
} finally {
  await browser.close();
  await server.close();
}

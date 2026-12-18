// Generates the pictures of the README (docs/assets/readme/) from the real
// termx frontend, run in headless Chromium on a made-up workspace
// (demo/fixture.ts) with Tauri's IPC answered by demo/harness.ts. The
// frontend is shown in a macOS window on a wallpaper (demo/frame.html), with
// the attributes of the macOS 26 window (`data-platform="macos"`,
// `data-titlebar="overlay"`, `data-material="vibrant"`). It never starts
// termx, a shell or Claude Code, and reads nothing of your own.
//
//   pnpm readme:assets              everything but the banner and sorting
//   pnpm readme:assets hero stills  only those (see TARGETS below)
//
// README_ASSETS_OUT=<folder> writes the pictures there instead, for a look
// before they replace those of the README.
//
// Needs ffmpeg on the PATH, and Chromium for Playwright once:
//   pnpm --filter @termx/readme-assets exec playwright install chromium
// Run it on a Mac: the window uses the fonts of macOS (SF Pro, SF Mono).

import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium } from "playwright";

import { startDemoServer } from "./server.mjs";

const OUT = process.env.README_ASSETS_OUT
  ? `${process.env.README_ASSETS_OUT.replace(/\/$/, "")}/`
  : fileURLToPath(new URL("../../docs/assets/readme/", import.meta.url));
const ICON = fileURLToPath(
  new URL("../../apps/desktop/src-tauri/icons/source/icon.svg", import.meta.url),
);

/** The window of termx, and the desktop around it. */
const WINDOW = { width: 1360, height: 830 };
const VIEWPORT = { width: 1480, height: 930 };
/** Where the window is on the desktop (frame.html centres it). */
const ORIGIN = {
  x: (VIEWPORT.width - WINDOW.width) / 2,
  y: (VIEWPORT.height - WINDOW.height) / 2,
};
/** Stills are taken at twice the size, for screens that have the pixels. */
const SCALE = 2;
/** Width of the GIFs: the 2x frames as they are, sharp on the screens that have the pixels. */
const GIF_WIDTH = VIEWPORT.width * SCALE;
const GIF_FPS = 15;

const THEMES = { dark: "termx-dark", light: "termx-light" };

// --- The page ----------------------------------------------------------------

/**
 * Opens the desktop with termx in it. Returns the page (the desktop, where
 * the pointer and the keys are drawn) and `app`, the frame of termx.
 */
async function demoPage(
  browser,
  url,
  { previewWidth = 480, theme = THEMES.dark, layout = "single", sort = "manual" } = {},
) {
  const page = await browser.newPage({ viewport: VIEWPORT, deviceScaleFactor: SCALE });
  await page.addInitScript((width) => {
    try {
      localStorage.setItem("termx.previewWidth", JSON.stringify(width));
    } catch {
      // Nothing to remember then.
    }
  }, previewWidth);
  page.on("pageerror", (error) => {
    console.error(`page error: ${error.message}`);
  });
  const query = new URLSearchParams({
    theme,
    layout,
    sort,
    w: String(WINDOW.width),
    h: String(WINDOW.height),
  });
  await page.goto(`${url}?${query.toString()}`);
  const app = await waitForApp(page);
  await app.waitForFunction(() => window.demo?.ready);
  await app.locator(".xterm-rows").first().waitFor();
  // Let the terminals draw and the fonts settle.
  await page.waitForTimeout(1400);
  await app.evaluate(() => {
    window.focus();
  });
  await installOverlay(page);
  return { page, app };
}

async function waitForApp(page) {
  for (let i = 0; i < 200; i++) {
    const frame = page.frames().find((f) => f.url().includes("/demo.html"));
    if (frame) return frame;
    await page.waitForTimeout(50);
  }
  throw new Error("the frame of termx did not load");
}

/**
 * A pointer and a key cap drawn over the desktop, for the recordings: a
 * headless browser draws neither, and a click nobody sees is hard to follow.
 */
async function installOverlay(page) {
  await page.addStyleTag({
    content: `
      #demo-cursor { position: fixed; left: 0; top: 0; z-index: 99999; pointer-events: none;
        width: 22px; height: 22px; transition: transform var(--move, 600ms) cubic-bezier(.4,0,.2,1);
        filter: drop-shadow(0 1px 2px rgba(0,0,0,.5)); }
      #demo-cursor.press { scale: .85; }
      #demo-keys { position: fixed; left: 50%; bottom: 82px; translate: -50% 0; z-index: 99999;
        pointer-events: none; display: flex; gap: 8px; align-items: center; padding: 9px 14px;
        border-radius: 14px; background: rgba(28,28,30,.84); backdrop-filter: blur(20px) saturate(180%);
        box-shadow: 0 0 0 0.5px rgba(255,255,255,.2), 0 10px 30px rgba(0,0,0,.4);
        color: #f5f5f7; font: 600 15px/1 -apple-system, sans-serif;
        opacity: 0; transition: opacity 180ms; }
      #demo-keys.show { opacity: 1; }
      #demo-keys kbd { font: 500 15px/1 -apple-system, sans-serif; min-width: 26px; text-align: center;
        padding: 6px 7px; border-radius: 7px; background: rgba(255,255,255,.13);
        box-shadow: inset 0 0 0 0.5px rgba(255,255,255,.22); }
      #demo-keys span { color: rgba(245,245,247,.78); font-weight: 500; margin-left: 4px; }`,
  });
  await page.evaluate(() => {
    const cursor = document.createElement("div");
    cursor.id = "demo-cursor";
    cursor.innerHTML =
      '<svg viewBox="0 0 22 22" width="22" height="22"><path d="M3 2 L3 18 L7.5 14 L10.5 20.5 L13 19.4 L10 13 L16 13 Z" fill="#000" stroke="#fff" stroke-width="1.4" stroke-linejoin="round"/></svg>';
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

/** Moves the drawn pointer, and the real one, to `x`, `y` of the desktop. */
async function moveTo(page, x, y, move = 650) {
  await page.evaluate(
    ({ x, y, move }) => {
      const cursor = document.getElementById("demo-cursor");
      cursor.style.setProperty("--move", `${String(move)}ms`);
      cursor.style.transform = `translate(${String(x - 3)}px, ${String(y - 2)}px)`;
    },
    { x, y, move },
  );
  await page.waitForTimeout(move + 60);
  await page.mouse.move(x, y, { steps: 4 });
}

/** Moves the drawn pointer to the middle of `locator` and clicks it. */
async function click(page, locator, { move = 650, pause = 250, modifiers = [] } = {}) {
  const box = await locator.boundingBox();
  if (!box) throw new Error(`nothing to click: ${String(locator)}`);
  const x = box.x + Math.min(box.width / 2, 120);
  const y = box.y + box.height / 2;
  await moveTo(page, x, y, move);
  await page.evaluate(() => document.getElementById("demo-cursor").classList.add("press"));
  for (const key of modifiers) await page.keyboard.down(key);
  await page.waitForTimeout(modifiers.length > 0 ? 500 : 0);
  await page.mouse.click(x, y);
  for (const key of modifiers) await page.keyboard.up(key);
  await page.waitForTimeout(120);
  await page.evaluate(() => document.getElementById("demo-cursor").classList.remove("press"));
  await page.waitForTimeout(pause);
}

/** Moves the pointer onto `locator` and leaves it there. */
async function hover(page, locator, { move = 650, dx = 0.5 } = {}) {
  const box = await locator.boundingBox();
  if (!box) throw new Error(`nothing to hover: ${String(locator)}`);
  await moveTo(page, box.x + box.width * dx, box.y + box.height / 2, move);
}

/** Shows keys, with what they do, at the bottom of the window. */
async function showKeys(page, caps, label, ms = 1500) {
  await page.evaluate(
    ({ caps, label, ms }) => {
      const keys = document.getElementById("demo-keys");
      keys.innerHTML = `${caps.map((cap) => `<kbd>${cap}</kbd>`).join("")}<span>${label}</span>`;
      keys.classList.add("show");
      clearTimeout(window.__keysTimer);
      window.__keysTimer = setTimeout(() => keys.classList.remove("show"), ms);
    },
    { caps, label, ms },
  );
}

/** Presses `key` and shows it, with what it does, at the bottom. */
async function press(page, key, caps, label) {
  await showKeys(page, caps, label);
  await page.waitForTimeout(350);
  await page.keyboard.press(key);
}

/** Types `text` a key at a time, as a person would. */
async function type(page, text, delay = 85) {
  for (const char of text) {
    await page.keyboard.type(char);
    if (delay > 0) await page.waitForTimeout(delay);
  }
}

/** The text `text` where the terminal shows it in a run of its own. */
const terminalText = (app, text) =>
  app
    .locator(".xterm-rows span")
    .filter({ hasText: new RegExp(`^${text}$`) })
    .first();

// --- Recording ----------------------------------------------------------------

/**
 * Records what `scene` does, from Chromium's own screencast (every frame it
 * paints, at full resolution), into `name`.gif.
 */
async function record(page, name, scene, clip = null) {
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
  // Only the part of the desktop `clip` says, in the coordinates of the window.
  const crop = clip
    ? `crop=${[
        `iw*${String(clip.width / VIEWPORT.width)}`,
        `ih*${String(clip.height / VIEWPORT.height)}`,
        `iw*${String((clip.x + ORIGIN.x) / VIEWPORT.width)}`,
        `ih*${String((clip.y + ORIGIN.y) / VIEWPORT.height)}`,
      ].join(":")},`
    : "";
  // One palette for the whole recording; only the rectangle that changed is
  // written again in each frame, so the wallpaper costs once.
  const filters = [
    `${crop}fps=${String(GIF_FPS)}`,
    `scale=${String(clip ? clip.width * SCALE : GIF_WIDTH)}:-1:flags=lanczos`,
    "split[a][b]",
    "[a]palettegen=max_colors=192:stats_mode=full[p]",
    "[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle",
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
  if (process.env.KEEP_FRAMES) console.log(`frames kept in ${dir}`);
  else rmSync(dir, { recursive: true, force: true });
  report(gif);
}

/** The whole desktop, or the part `clip` says (in the coordinates of the window). */
async function still(page, name, clip = null) {
  const file = join(OUT, `${name}.png`);
  await hideCursor(page);
  await page.screenshot({
    path: file,
    ...(clip ? { clip: { ...clip, x: clip.x + ORIGIN.x, y: clip.y + ORIGIN.y } } : {}),
  });
  report(file);
}

function report(file) {
  const size = statSync(file).size;
  console.log(`${file}  ${(size / 1024).toFixed(0)} KiB`);
}

/** The window with a margin of desktop around it, for the stills of the whole window. */
const WINDOW_SHOT = { x: -40, y: -32, width: WINDOW.width + 80, height: WINDOW.height + 76 };

// --- What is made ---------------------------------------------------------------

const TARGETS = {
  /** The tour at the top of the README. */
  async hero(browser, url) {
    const { page, app } = await demoPage(browser, url);
    await record(page, "hero", async () => {
      await page.waitForTimeout(1800);
      // A session asks for permission: the island names it.
      await app.evaluate(() => {
        window.demo.askPermission();
      });
      await page.waitForTimeout(1700);
      await click(page, app.locator("[data-testid='attention-island-button']"));
      await page.waitForTimeout(500);
      await app.locator("[data-testid='waiting-allow']:not([disabled])").waitFor();
      await page.waitForTimeout(700);
      await click(page, app.locator("[data-testid='waiting-allow']"));
      await page.waitForTimeout(1600);
      // What Claude changed, file by file.
      await press(page, "Shift+Meta+KeyG", ["⇧", "⌘", "G"], "Changes");
      await page.waitForTimeout(1100);
      await click(page, app.locator(".change-item").first());
      await page.waitForTimeout(3000);
    });
    await page.close();
  },

  /**
   * The island: a session asks for permission, the island names it, the
   * popover shows the prompt, Allow arms after a second and answers it, and
   * the session carries on, in the pane below.
   */
  async island(browser, url) {
    const { page, app } = await demoPage(browser, url, { layout: "split" });
    // Nothing else waits: the island appears with the request.
    await app.evaluate(() => {
      window.demo.setAgent("pg", "done");
    });
    await page.waitForTimeout(300);
    await record(page, "island", async () => {
      await page.waitForTimeout(1500);
      await app.evaluate(() => {
        window.demo.askPermission();
      });
      await page.waitForTimeout(1900);
      await click(page, app.locator("[data-testid='attention-island-button']"));
      // Allow stays disabled for a moment after the popover opens, so that a
      // click meant for something else does not answer: wait on it.
      await hover(page, app.locator("[data-testid='waiting-allow']"), { move: 450 });
      await app.locator("[data-testid='waiting-allow']:not([disabled])").waitFor();
      await page.waitForTimeout(700);
      await click(page, app.locator("[data-testid='waiting-allow']"), { move: 120 });
      await page.waitForTimeout(700);
      await moveTo(page, ORIGIN.x + 1000, ORIGIN.y + 640, 700);
      await page.waitForTimeout(2800);
    });
    await page.close();
  },

  /** Two sessions wait: the island counts them, and one key goes to each. */
  async attention(browser, url) {
    const { page, app } = await demoPage(browser, url);
    await record(page, "attention", async () => {
      await page.waitForTimeout(1200);
      await app.evaluate(() => {
        window.demo.askPermission();
      });
      await page.waitForTimeout(2000);
      await press(page, "Shift+Meta+KeyA", ["⇧", "⌘", "A"], "Go to the session waiting longest");
      await page.waitForTimeout(2400);
      await press(page, "Shift+Meta+KeyA", ["⇧", "⌘", "A"], "Then to the next");
      await page.waitForTimeout(2000);
      await showKeys(page, ["1"], "Answer in the terminal");
      await page.waitForTimeout(400);
      await page.keyboard.press("Digit1");
      await page.waitForTimeout(2600);
    });
    await page.close();
  },

  /** The preview of a file, the changes of the repository and a diff. */
  async preview(browser, url) {
    const { page, app } = await demoPage(browser, url);
    await record(page, "preview", async () => {
      await page.waitForTimeout(800);
      await showKeys(page, ["⌘", "click"], "Preview a file path");
      await click(page, terminalText(app, "src/pty/reader\\.rs"), { modifiers: ["Meta"] });
      await page.waitForTimeout(1800);
      await press(page, "Shift+Meta+KeyG", ["⇧", "⌘", "G"], "Changes");
      await page.waitForTimeout(1200);
      await click(page, app.locator(".change-item").first());
      await page.waitForTimeout(1800);
      await click(page, app.locator(".preview-pane [aria-label='Show the file']"));
      await page.waitForTimeout(1600);
      await click(page, app.locator(".preview-pane [aria-label='Back']"), { move: 500 });
      await page.waitForTimeout(700);
      await click(page, app.locator(".change-item").nth(1));
      await page.waitForTimeout(1800);
    });
    await page.close();
  },

  /**
   * The sidebar sorted by recent use: a session clicked stays under the
   * pointer, then the rows spring to their places once it leaves; and the
   * menu that switches the sort. Not made by default: for a pull request.
   */
  async sorting(browser, url) {
    const { page, app } = await demoPage(browser, url, { sort: "recent" });
    const sidebarClip = { x: -28, y: -28, width: 320, height: 640 };
    const row = (title) => app.locator("[data-testid='session-row']").filter({ hasText: title });
    await record(
      page,
      "sorting",
      async () => {
        await page.waitForTimeout(900);
        await click(page, row("Upgrade Astro"), { pause: 900 });
        // Away from the sidebar: the rows move now.
        await moveTo(page, ORIGIN.x + 820, ORIGIN.y + 420, 700);
        await page.waitForTimeout(1300);
        await click(page, row("zsh"), { pause: 900 });
        await moveTo(page, ORIGIN.x + 860, ORIGIN.y + 480, 700);
        await page.waitForTimeout(1600);
      },
      sidebarClip,
    );
    // The menu at the bottom of the sidebar, with the sort in effect.
    await click(page, app.locator("[data-testid='footer-more']"), { pause: 500 });
    await hover(page, app.locator("[data-testid='sort-recent']"), { move: 300 });
    await hideCursor(page);
    await page.waitForTimeout(900);
    await still(page, "sorting-menu", { x: -28, y: 500, width: 360, height: 358 });
    await page.close();
  },

  /** The stills, in the dark and the light theme. */
  async stills(browser, url) {
    for (const [suffix, theme] of Object.entries(THEMES)) {
      await windowStills(browser, url, theme, suffix);
      await hoverStill(browser, url, theme, suffix);
    }
  },

  /** Which agent runs in each session, in the dark and the light theme. */
  async agents(browser, url) {
    for (const [suffix, theme] of Object.entries(THEMES)) {
      await agentStills(browser, url, theme, suffix);
    }
  },

  /**
   * The name of termx with its icon, on a graphite card of its own: one
   * picture that reads the same on a light and a dark page, whatever the theme
   * of GitHub and of the system. The icon is read from ICON, at any size
   * (it needs a viewBox): change the icon, then `pnpm readme:assets banner`.
   */
  async banner(browser) {
    const icon = readFileSync(ICON, "utf8").replace(/<!--[\s\S]*?-->/g, "");
    const page = await browser.newPage({
      viewport: { width: 880, height: 240 },
      deviceScaleFactor: SCALE,
    });
    // The gradient is painted on a canvas by hand: Chromium dithers its own
    // gradients, and that noise would make the PNG several times bigger.
    await page.setContent(`<!doctype html><html><body style="margin:0;background:transparent">
      <style>.icon svg { display: block; width: 100%; height: 100%; }</style>
      <div style="position:relative;height:240px;border-radius:28px;overflow:hidden;
        display:flex;align-items:center;justify-content:center;gap:28px;
        font-family:-apple-system,'SF Pro Display','Segoe UI',Inter,sans-serif">
        <canvas id="bg" style="position:absolute;inset:0;width:100%;height:100%"></canvas>
        <div style="position:absolute;inset:0;border-radius:28px;box-shadow:inset 0 0 0 1px rgba(255,255,255,0.08)"></div>
        <div class="icon" style="position:relative;width:160px;height:160px">${icon}</div>
        <div style="position:relative">
          <div style="font:700 88px/1 ui-monospace,Menlo,monospace;letter-spacing:-3px;color:#f5f5f7">termx</div>
          <div style="margin-top:14px;font-size:24px;font-weight:500;line-height:1.25;color:#c7c7cc">The terminal for running many Claude&nbsp;Code sessions</div>
        </div>
      </div>
      <script>
        const canvas = document.getElementById("bg");
        const w = 880, h = 240, s = devicePixelRatio;
        canvas.width = w * s;
        canvas.height = h * s;
        const ctx = canvas.getContext("2d");
        // Pixel by pixel, rounded and never dithered.
        const mix = (from, to, t) => from.map((c, i) => c + (to[i] - c) * t);
        const stops = [[0, [35, 35, 39]], [0.55, [25, 25, 28]], [1, [29, 27, 33]]];
        // Soft glows: [centre x, centre y, radius x, radius y, colour, strength].
        const glows = [
          [0, 0, 0.42, 0.84, [106, 75, 196], 0.3],
          [1, 0, 0.35, 0.77, [29, 127, 150], 0.22],
          [0.85, 1.2, 0.49, 0.63, [138, 58, 94], 0.2],
        ];
        const image = ctx.createImageData(canvas.width, canvas.height);
        for (let py = 0; py < canvas.height; py++) {
          for (let px = 0; px < canvas.width; px++) {
            const x = px / canvas.width, y = py / canvas.height;
            const t = Math.min(1, Math.max(0, x * 0.12 + y * 0.88));
            const k = t < stops[1][0] ? 0 : 1;
            let rgb = mix(stops[k][1], stops[k + 1][1], (t - stops[k][0]) / (stops[k + 1][0] - stops[k][0]));
            for (const [cx, cy, rx, ry, color, alpha] of glows) {
              const d = Math.hypot((x - cx) / rx, (y - cy) / ry);
              const fall = Math.max(0, 1 - d);
              rgb = mix(rgb, color, alpha * fall * fall * (3 - 2 * fall));
            }
            const i = (py * canvas.width + px) * 4;
            image.data[i] = Math.round(rgb[0]);
            image.data[i + 1] = Math.round(rgb[1]);
            image.data[i + 2] = Math.round(rgb[2]);
            image.data[i + 3] = 255;
          }
        }
        ctx.putImageData(image, 0, 0);
      </script></body></html>`);
    await page.waitForTimeout(200);
    const file = join(OUT, "banner.png");
    // Only the rounded corners stay transparent.
    await page.screenshot({ path: file, omitBackground: true });
    report(file);
    await page.close();
  },
};

/**
 * Which coding agent runs in each session, as text: the sidebar (Claude
 * Code, Codex and Gemini CLI side by side) and the subtitle of the toolbar.
 * Not part of the README: made when asked for.
 */
async function agentStills(browser, url, theme, suffix) {
  const { page, app } = await demoPage(browser, url, { theme });
  await hideCursor(page);
  await still(page, `agents-sidebar-${suffix}`, { x: -28, y: -28, width: 320, height: 886 });
  await app.locator("[data-testid='session-row'][data-session-id='notes']").click();
  await page.waitForTimeout(600);
  await hideCursor(page);
  await still(page, `agents-toolbar-${suffix}`, { x: -28, y: -28, width: 900, height: 120 });
  await page.close();
}

/** The window, its sidebar, the palette, the inbox and the settings. */
async function windowStills(browser, url, theme, suffix) {
  const { page, app } = await demoPage(browser, url, { theme });
  // Every state at once: the session that asks for permission waits too.
  await app.evaluate(() => {
    window.demo.askPermission();
  });
  await page.waitForTimeout(700);
  // The sidebar on its glass, with a little of the desktop around it.
  await still(page, `sidebar-${suffix}`, { x: -28, y: -28, width: 320, height: 886 });

  // The command palette, a few letters in.
  await page.keyboard.press("Shift+Meta+KeyP");
  await page.waitForTimeout(500);
  await type(page, "split", 0);
  await page.waitForTimeout(500);
  await still(page, `palette-${suffix}`, WINDOW_SHOT);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(400);

  // The activity inbox.
  await page.keyboard.press("Shift+Meta+KeyI");
  await page.waitForTimeout(700);
  await still(page, `inbox-${suffix}`, WINDOW_SHOT);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(400);

  // The settings, over the window.
  await page.keyboard.press("Meta+Comma");
  await page.waitForTimeout(800);
  await still(page, `settings-${suffix}`, WINDOW_SHOT);
  await page.close();
}

/** A quick look at a PDF: the card shown while the pointer rests on its path. */
async function hoverStill(browser, url, theme, suffix) {
  const { page, app } = await demoPage(browser, url, { theme });
  await app.evaluate(() => {
    window.demo.hoverScene();
  });
  await page.waitForTimeout(800);
  const link = terminalText(app, "docs/pty-batching\\.pdf");
  await hover(page, link, { move: 0, dx: 0.55 });
  await app
    .locator("[data-testid='hover-card'] canvas")
    .first()
    .waitFor({ timeout: 8000 })
    .catch(() => undefined);
  await page.waitForTimeout(1200);
  const card = await app.locator("[data-testid='hover-card']").boundingBox();
  const path = await link.boundingBox();
  if (!card || !path) throw new Error("the card shown on hover did not open");
  // The pointer stays where it rests, on the path.
  const margin = 36;
  // From the left edge of the terminal, so that its lines start whole.
  const screen = await app.locator(".xterm-screen").first().boundingBox();
  const x0 = Math.min(card.x, path.x, screen ? screen.x - 10 : path.x) - (screen ? 0 : margin);
  const y0 = Math.min(card.y, path.y) - margin;
  // Room on the right for the hint of the link, next to the pointer.
  const x1 = Math.max(card.x + card.width, path.x + path.width) + margin + 70;
  const y1 = Math.max(card.y + card.height, path.y + path.height) + margin;
  const file = join(OUT, `hover-pdf-${suffix}.png`);
  await page.screenshot({ path: file, clip: { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } });
  report(file);
  await page.close();
}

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
    // The banner changes only with the icon, and the pictures of the sorting
    // and of the agents are not in the README: made when asked for.
    if (
      wanted.length === 0 ? !["banner", "sorting", "agents"].includes(name) : wanted.includes(name)
    )
      await make(browser, server.url);
  }
} finally {
  await browser.close();
  await server.close();
}
